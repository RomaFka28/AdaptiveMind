use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::error::Result;
use crate::memory::MemoryEngine;
use crate::storage::Storage;
use crate::types::{MemoryRecord, MemoryType};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsolidationReport {
    pub duplicates_archived: usize,
    pub stale_archived: usize,
    pub episodes_compressed: usize,
    pub contradictions_found: usize,
    pub low_utility_flagged: usize,
}

#[derive(Clone)]
pub struct ConsolidationEngine {
    storage: Storage,
    memory: MemoryEngine,
}

impl ConsolidationEngine {
    pub fn new(storage: Storage) -> Self {
        Self {
            memory: MemoryEngine::new(storage.clone()),
            storage,
        }
    }

    /// Merges duplicate memories (preserving provenance by archiving secondary copies),
    /// archives stale records older than `archive_after_days`, and detects contradictions.
    pub fn run(
        &self,
        project_id: Option<&str>,
        archive_after_days: i64,
    ) -> Result<ConsolidationReport> {
        let mut report = ConsolidationReport {
            duplicates_archived: 0,
            stale_archived: 0,
            episodes_compressed: 0,
            contradictions_found: 0,
            low_utility_flagged: 0,
        };

        let records = self.memory.list_scoped(project_id, false, None, 2000)?;
        let mut by_key: HashMap<(String, String), Vec<MemoryRecord>> = HashMap::new();

        for rec in records {
            if rec.status == crate::types::KnowledgeStatus::Archived {
                continue;
            }
            if rec.memory_type == MemoryType::Episodic {
                continue;
            }
            let key = (
                rec.memory_type.as_str().to_string(),
                rec.title.trim().to_lowercase(),
            );
            by_key.entry(key).or_default().push(rec);
        }

        let cutoff = Utc::now() - chrono::Duration::days(archive_after_days.max(1));

        for ((_mtype, _title), mut group) in by_key {
            if group.len() > 1 {
                // Keep the highest-confidence, most-successful record; archive exact/near duplicates.
                group.sort_by(|a, b| {
                    let score_a =
                        a.confidence * a.status.weight() + (a.success_count as f64) * 0.05;
                    let score_b =
                        b.confidence * b.status.weight() + (b.success_count as f64) * 0.05;
                    score_b
                        .partial_cmp(&score_a)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let primary_id = group[0].id.clone();
                let mut total_succ = group[0].success_count;
                let mut total_fail = group[0].failure_count;
                for dup in group.into_iter().skip(1) {
                    total_succ += dup.success_count;
                    total_fail += dup.failure_count;
                    self.storage.with_conn(|conn| {
                        conn.execute(
                            "UPDATE memories SET status = 'archived', updated_at = ?1 WHERE id = ?2",
                            params![Utc::now().to_rfc3339(), &dup.id],
                        )?;
                        Ok(())
                    })?;
                    report.duplicates_archived += 1;
                }
                self.storage.with_conn(|conn| {
                    conn.execute(
                        "UPDATE memories SET success_count = ?1, failure_count = ?2 WHERE id = ?3",
                        params![total_succ, total_fail, &primary_id],
                    )?;
                    Ok(())
                })?;
            } else {
                let rec = &group[0];
                if rec.status == crate::types::KnowledgeStatus::Stale && rec.updated_at < cutoff {
                    self.storage.with_conn(|conn| {
                        conn.execute(
                            "UPDATE memories SET status = 'archived', updated_at = ?1 WHERE id = ?2",
                            params![Utc::now().to_rfc3339(), &rec.id],
                        )?;
                        Ok(())
                    })?;
                    report.stale_archived += 1;
                }
                if rec.failure_count >= 3 && rec.failure_count > rec.success_count {
                    report.low_utility_flagged += 1;
                }
            }
        }

        // Compressive consolidation: archive episodic memories subsumed by verified
        // procedural/negative/semantic memories or superseded by a newer identical-title episode.
        let active = self.memory.list_scoped(project_id, false, None, 2000)?;
        let mut verified_titles: HashSet<String> = HashSet::new();
        let mut verified_contents: HashSet<String> = HashSet::new();
        let mut episodic_by_title: HashMap<String, Vec<&MemoryRecord>> = HashMap::new();

        for rec in &active {
            if rec.status == crate::types::KnowledgeStatus::Archived {
                continue;
            }
            if rec.status == crate::types::KnowledgeStatus::Verified
                && matches!(
                    rec.memory_type,
                    MemoryType::Procedural | MemoryType::Negative | MemoryType::Semantic
                )
            {
                let norm_title = rec.title.trim().to_lowercase();
                if !norm_title.is_empty() {
                    verified_titles.insert(norm_title);
                }
                let norm_content = rec.content.trim().to_lowercase();
                if !norm_content.is_empty() {
                    verified_contents.insert(norm_content);
                }
            } else if rec.memory_type == MemoryType::Episodic {
                let norm_title = rec.title.trim().to_lowercase();
                episodic_by_title.entry(norm_title).or_default().push(rec);
            }
        }

        for (norm_title, mut eps) in episodic_by_title {
            eps.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
            let mut kept_newest = false;
            for ep in eps {
                let norm_content = ep.content.trim().to_lowercase();
                let subsumed = (!norm_title.is_empty() && verified_titles.contains(&norm_title))
                    || (!norm_content.is_empty() && verified_contents.contains(&norm_content));
                if subsumed || kept_newest {
                    self.storage.with_conn(|conn| {
                        conn.execute(
                            "UPDATE memories SET status = 'archived', updated_at = ?1 WHERE id = ?2",
                            params![Utc::now().to_rfc3339(), &ep.id],
                        )?;
                        Ok(())
                    })?;
                    report.episodes_compressed += 1;
                } else if ep.status == crate::types::KnowledgeStatus::Stale
                    && ep.updated_at < cutoff
                {
                    self.storage.with_conn(|conn| {
                        conn.execute(
                            "UPDATE memories SET status = 'archived', updated_at = ?1 WHERE id = ?2",
                            params![Utc::now().to_rfc3339(), &ep.id],
                        )?;
                        Ok(())
                    })?;
                    report.stale_archived += 1;
                } else {
                    kept_newest = true;
                }
            }
        }

        // Simple contradiction detection: matching title exists in both semantic/procedural and negative memory.
        let pos_titles: HashMap<String, &MemoryRecord> = active
            .iter()
            .filter(|m| {
                matches!(m.memory_type, MemoryType::Semantic | MemoryType::Procedural)
                    && m.status != crate::types::KnowledgeStatus::Archived
            })
            .map(|m| (m.title.trim().to_lowercase(), m))
            .collect();
        for neg in active.iter().filter(|m| {
            m.memory_type == MemoryType::Negative
                && m.status != crate::types::KnowledgeStatus::Archived
        }) {
            let norm = neg.title.trim().to_lowercase();
            let stripped = norm
                .trim_start_matches("avoid: ")
                .trim_start_matches("failed: ");
            if pos_titles.contains_key(&norm) || pos_titles.contains_key(stripped) {
                report.contradictions_found += 1;
            }
        }

        let _ = self.storage.log_audit(
            project_id,
            "consolidation_engine",
            "consolidate",
            "memories",
            project_id.unwrap_or("global"),
            None,
            Some(&serde_json::to_value(&report).unwrap_or_default()),
        );

        Ok(report)
    }
}
