use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::error::Result;
use crate::memory::MemoryEngine;
use crate::security::frame_untrusted_memory;
use crate::storage::Storage;
use crate::types::{estimate_tokens, KnowledgeStatus, MemoryRecord, MemoryType};
use crate::world_model::WorldModelEngine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalQuery {
    pub query: String,
    pub project_id: Option<String>,
    #[serde(default = "default_true")]
    pub include_global: bool,
    pub memory_types: Option<Vec<MemoryType>>,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: i64,
    #[serde(default = "default_min_conf")]
    pub min_confidence: f64,
    #[serde(default = "default_true")]
    pub frame_untrusted: bool,
    #[serde(default)]
    pub query_embedding: Option<Vec<f32>>,
}

fn default_true() -> bool {
    true
}
fn default_limit() -> usize {
    12
}
fn default_max_tokens() -> i64 {
    1200
}
fn default_min_conf() -> f64 {
    0.2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievedItem {
    pub memory: MemoryRecord,
    pub score: f64,
    pub match_reason: String,
    pub rendered: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalResult {
    pub items: Vec<RetrievedItem>,
    pub total_tokens: i64,
    pub budget_tokens: i64,
    pub world_entity_hints: Vec<String>,
}

#[derive(Clone)]
pub struct RetrievalEngine {
    storage: Storage,
    memory: MemoryEngine,
    world: WorldModelEngine,
}

impl RetrievalEngine {
    pub fn new(storage: Storage) -> Self {
        Self {
            memory: MemoryEngine::new(storage.clone()),
            world: WorldModelEngine::new(storage.clone()),
            storage,
        }
    }

    /// Hybrid retrieval combining SQLite FTS5 BM25, exact identifier match, optional vector
    /// cosine similarity, and World Model entity hints—strictly capped by `max_tokens`.
    pub fn search(&self, q: &RetrievalQuery) -> Result<RetrievalResult> {
        let mut candidates: HashMap<String, (MemoryRecord, f64, Vec<&'static str>)> =
            HashMap::new();

        // 1. SQLite FTS5 BM25 search.
        let fts_query = sanitize_fts_query(&q.query);
        if !fts_query.is_empty() {
            let fts_hits = self.storage.with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT m.id, bm25(memories_fts) AS rank
                     FROM memories_fts
                     JOIN memories m ON m.rowid = memories_fts.rowid
                     WHERE memories_fts MATCH ?1
                     ORDER BY rank ASC
                     LIMIT 60",
                )?;
                let rows = stmt
                    .query_map(params![fts_query], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                Ok(rows)
            })?;

            for (id, bm25_rank) in fts_hits {
                if let Ok(rec) = self.memory.get(&id) {
                    if !in_scope(&rec, q.project_id.as_deref(), q.include_global) {
                        continue;
                    }
                    // SQLite bm25() is lower-is-better (often negative).
                    let rel = 1.0 / (1.0 + bm25_rank.max(-10.0).abs().recip().min(5.0));
                    let entry = candidates
                        .entry(rec.id.clone())
                        .or_insert((rec, 0.0, Vec::new()));
                    entry.1 += rel * 0.65;
                    entry.2.push("fts5");
                }
            }
        }

        let q_lower = q.query.trim().to_lowercase();
        let symbol_tokens = extract_symbol_tokens(&q.query);

        // 1b. Scoped SQLite LIKE lookup for symbol/operator tokens that FTS5 strips.
        let mut symbol_scored_ids: HashSet<String> = HashSet::new();
        if !symbol_tokens.is_empty() {
            let mut symbol_hits: HashMap<String, usize> = HashMap::new();
            for tok in &symbol_tokens {
                let pattern = format!("%{}%", escape_like(tok));
                let ids = self.storage.with_conn(|conn| {
                    let mut sql =
                        String::from("SELECT id FROM memories WHERE status != 'archived'");
                    let mut bind_params: Vec<rusqlite::types::Value> = Vec::new();
                    match (q.project_id.as_deref(), q.include_global) {
                        (Some(pid), true) => {
                            sql.push_str(" AND (project_id = ? OR project_id IS NULL)");
                            bind_params.push(pid.to_string().into());
                        }
                        (Some(pid), false) => {
                            sql.push_str(" AND project_id = ?");
                            bind_params.push(pid.to_string().into());
                        }
                        (None, _) => {
                            sql.push_str(" AND project_id IS NULL");
                        }
                    }
                    sql.push_str(
                        " AND (LOWER(title) LIKE ? ESCAPE '\\' OR LOWER(content) LIKE ? ESCAPE '\\')
                          ORDER BY updated_at DESC LIMIT 60",
                    );
                    bind_params.push(pattern.clone().into());
                    bind_params.push(pattern.into());

                    let mut stmt = conn.prepare(&sql)?;
                    let rows = stmt
                        .query_map(rusqlite::params_from_iter(bind_params), |r| {
                            r.get::<_, String>(0)
                        })?
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    Ok(rows)
                })?;

                for id in ids {
                    *symbol_hits.entry(id).or_insert(0) += 1;
                }
            }

            let total_sym = symbol_tokens.len() as f64;
            for (id, matched) in symbol_hits {
                if let Ok(rec) = self.memory.get(&id) {
                    if !in_scope(&rec, q.project_id.as_deref(), q.include_global) {
                        continue;
                    }
                    symbol_scored_ids.insert(rec.id.clone());
                    let entry = candidates
                        .entry(rec.id.clone())
                        .or_insert((rec, 0.0, Vec::new()));
                    entry.1 += 0.55 * (matched as f64 / total_sym);
                    if !entry.2.contains(&"symbol") {
                        entry.2.push("symbol");
                    }
                }
            }
        }

        // 2. Scoped scan for exact identifier / substring + optional cosine embedding match.
        let scoped =
            self.memory
                .list_scoped(q.project_id.as_deref(), q.include_global, None, 200)?;
        let q_terms: Vec<&str> = q_lower
            .split_whitespace()
            .filter(|t| t.len() >= 2)
            .collect();

        for rec in scoped {
            let title_l = rec.title.to_lowercase();
            let content_l = rec.content.to_lowercase();
            let mut bonus = 0.0;
            let mut reasons = Vec::new();

            if !q_lower.is_empty() && (title_l.contains(&q_lower) || content_l.contains(&q_lower)) {
                bonus += 0.45;
                reasons.push("exact");
            } else if !q_terms.is_empty() {
                let matched = q_terms
                    .iter()
                    .filter(|t| title_l.contains(**t) || content_l.contains(**t))
                    .count();
                if matched > 0 {
                    bonus += 0.25 * (matched as f64 / q_terms.len() as f64);
                    reasons.push("term");
                }
            }

            if !symbol_tokens.is_empty() && !symbol_scored_ids.contains(&rec.id) {
                let matched = symbol_tokens
                    .iter()
                    .filter(|tok| {
                        title_l.contains(tok.as_str()) || content_l.contains(tok.as_str())
                    })
                    .count();
                if matched > 0 {
                    bonus += 0.55 * (matched as f64 / symbol_tokens.len() as f64);
                    reasons.push("symbol");
                }
            }

            if let Some(q_emb) = q.query_embedding.as_deref() {
                if let Ok(Some(m_emb)) = self.memory.get_embedding(&rec.id) {
                    let sim = cosine_similarity(q_emb, &m_emb);
                    if sim > 0.1 {
                        bonus += sim * 0.45;
                        reasons.push("embedding");
                    }
                }
            }

            if bonus > 0.0 {
                let entry = candidates
                    .entry(rec.id.clone())
                    .or_insert((rec, 0.0, Vec::new()));
                entry.1 += bonus;
                for r in reasons {
                    if !entry.2.contains(&r) {
                        entry.2.push(r);
                    }
                }
            }
        }

        // 3. World Model entity & transition hints (1-hop context).
        let mut world_entity_hints = Vec::new();
        if let Some(pid) = q.project_id.as_deref() {
            if let Ok(ents) = self.world.query_entities(pid, None, Some(&q.query), 5) {
                for e in ents {
                    world_entity_hints.push(format!("{:?}:{}:{}", e.kind, e.name, e.status));
                }
            }
            if let Ok(transitions) = self.world.list_transitions(pid, None) {
                let mut added = 0usize;
                for t in transitions {
                    let action_l = t.action.to_lowercase();
                    let matches_query = !q_lower.is_empty() && action_l.contains(&q_lower);
                    let matches_symbol = symbol_tokens
                        .iter()
                        .any(|tok| action_l.contains(tok.as_str()));
                    if matches_query || matches_symbol {
                        world_entity_hints.push(format!(
                            "Transition:{}:ok={},fail={}",
                            t.action, t.success_count, t.failure_count
                        ));
                        added += 1;
                        if added >= 3 {
                            break;
                        }
                    }
                }
            }
        }

        // 4. Multi-factor scoring, filtering, deduplication, and strict token budget cap.
        let now = Utc::now();
        let allowed_types: Option<HashSet<MemoryType>> =
            q.memory_types.as_ref().map(|v| v.iter().copied().collect());

        let mut scored: Vec<(MemoryRecord, f64, String)> = candidates
            .into_values()
            .filter(|(rec, _, _)| {
                rec.status != KnowledgeStatus::Archived
                    && rec.confidence >= q.min_confidence
                    && allowed_types
                        .as_ref()
                        .map(|s| s.contains(&rec.memory_type))
                        .unwrap_or(true)
            })
            .map(|(rec, base_rel, reasons)| {
                let age_days = (now - rec.updated_at).num_seconds().max(0) as f64 / 86_400.0;
                let recency = (-age_days / 90.0).exp().clamp(0.25, 1.0);
                let total_uses = rec.success_count + rec.failure_count;
                let success_ratio = if total_uses > 0 {
                    (rec.success_count as f64 + 1.0) / (total_uses as f64 + 2.0)
                } else {
                    0.5
                };
                // Boost negative memory slightly so agents remember known pitfalls.
                let type_boost = match rec.memory_type {
                    MemoryType::Negative => 1.15,
                    MemoryType::Procedural => 1.05,
                    _ => 1.0,
                };
                let final_score = base_rel
                    * (0.4 + 0.6 * rec.confidence)
                    * rec.status.weight()
                    * (0.6 + 0.4 * success_ratio)
                    * (0.7 + 0.3 * recency)
                    * type_boost;
                (rec, final_score, reasons.join("+"))
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let mut items = Vec::new();
        let mut seen_hashes = HashSet::new();
        let mut total_tokens = 0i64;
        let budget = q.max_tokens.max(1);

        for (rec, score, reason) in scored {
            if items.len() >= q.limit {
                break;
            }
            if !seen_hashes.insert(rec.content_hash.clone()) {
                continue;
            }
            let rendered = if q.frame_untrusted {
                frame_untrusted_memory(
                    &rec.id,
                    rec.memory_type.as_str(),
                    rec.status.as_str(),
                    &format!("{}: {}", rec.title, rec.content),
                )
            } else {
                format!(
                    "[{}|{}] {}: {}",
                    rec.memory_type.as_str(),
                    rec.status.as_str(),
                    rec.title,
                    rec.content
                )
            };
            let tok = estimate_tokens(&rendered);
            if total_tokens + tok > budget {
                continue;
            }
            total_tokens += tok;
            items.push(RetrievedItem {
                memory: rec,
                score,
                match_reason: reason,
                rendered,
            });
        }

        Ok(RetrievalResult {
            items,
            total_tokens,
            budget_tokens: budget,
            world_entity_hints,
        })
    }
}

fn in_scope(rec: &MemoryRecord, project_id: Option<&str>, include_global: bool) -> bool {
    match (rec.project_id.as_deref(), project_id) {
        (None, _) => include_global || project_id.is_none(),
        (Some(rp), Some(qp)) => rp == qp,
        (Some(_), None) => false,
    }
}

fn sanitize_fts_query(raw: &str) -> String {
    let tokens: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| t.len() >= 2)
        .map(|t| format!("\"{t}\""))
        .collect();
    tokens.join(" OR ")
}

fn extract_symbol_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in raw.split_whitespace() {
        let trimmed = part
            .trim_matches(|c| matches!(c, '\'' | '"' | '`'))
            .trim_end_matches([',', '.', ';', '?', '!']);
        if trimmed.is_empty() {
            continue;
        }
        if !trimmed
            .chars()
            .any(|c| c.is_ascii_punctuation() && c != '_')
        {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if seen.insert(lower.clone()) {
            out.push(lower);
            if out.len() >= 6 {
                break;
            }
        }
    }
    out
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        let xf = *x as f64;
        let yf = *y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}
