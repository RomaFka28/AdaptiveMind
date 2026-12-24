use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AdaptiveMindError, Result};
use crate::security::{redact_json, redact_secrets};
use crate::storage::Storage;
use crate::types::{
    estimate_tokens, hash_text, parse_dt, KnowledgeStatus, KnowledgeVersion, MemoryRecord,
    MemoryType,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMemory {
    pub project_id: Option<String>,
    pub memory_type: MemoryType,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub provenance_json: serde_json::Value,
    pub confidence: f64,
    pub status: KnowledgeStatus,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Clone)]
pub struct MemoryEngine {
    storage: Storage,
}

impl MemoryEngine {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    fn row_to_memory(r: &Row<'_>) -> rusqlite::Result<MemoryRecord> {
        Ok(MemoryRecord {
            id: r.get(0)?,
            project_id: r.get(1)?,
            memory_type: r
                .get::<_, String>(2)?
                .parse()
                .unwrap_or(MemoryType::Semantic),
            title: r.get(3)?,
            content: r.get(4)?,
            provenance_json: serde_json::from_str(&r.get::<_, String>(5)?)
                .unwrap_or(serde_json::Value::Object(Default::default())),
            confidence: r.get(6)?,
            status: r
                .get::<_, String>(7)?
                .parse()
                .unwrap_or(KnowledgeStatus::Observation),
            success_count: r.get(8)?,
            failure_count: r.get(9)?,
            token_estimate: r.get(10)?,
            content_hash: r.get(11)?,
            created_at: parse_dt(&r.get::<_, String>(12)?),
            updated_at: parse_dt(&r.get::<_, String>(13)?),
            expires_at: r.get::<_, Option<String>>(14)?.map(|s| parse_dt(&s)),
        })
    }

    /// Inserts a new memory (or reinforces an existing duplicate with the same scope + hash).
    /// Secrets are redacted prior to persistence, and version snapshots are recorded.
    pub fn record(
        &self,
        input: NewMemory,
        embedding: Option<&[f32]>,
    ) -> Result<(MemoryRecord, bool)> {
        let title = redact_secrets(input.title.trim());
        let content = redact_secrets(input.content.trim());
        let provenance = redact_json(&input.provenance_json);
        let confidence = input.confidence.clamp(0.0, 1.0);
        let content_hash = hash_text(&format!(
            "{}|{}|{}|{}",
            input.project_id.as_deref().unwrap_or("global"),
            input.memory_type.as_str(),
            title.to_lowercase(),
            content
        ));
        let token_est = estimate_tokens(&format!("{title}\n{content}"));
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let emb_bytes = embedding.map(encode_f32_vec);

        let existing = self.find_by_hash(input.project_id.as_deref(), &content_hash)?;
        if let Some(mut rec) = existing {
            let new_conf = (rec.confidence.max(confidence) + 0.05).min(0.99);
            let new_status = if rec.status == KnowledgeStatus::Observation
                && input.status == KnowledgeStatus::Verified
            {
                KnowledgeStatus::Verified
            } else {
                rec.status
            };
            self.storage.with_conn(|conn| {
                conn.execute(
                    "UPDATE memories
                     SET confidence = ?1, status = ?2, success_count = success_count + 1, updated_at = ?3
                     WHERE id = ?4",
                    params![new_conf, new_status.as_str(), &now_str, &rec.id],
                )?;
                Ok(())
            })?;
            rec.confidence = new_conf;
            rec.status = new_status;
            rec.success_count += 1;
            rec.updated_at = now;
            return Ok((rec, false));
        }

        let id = Uuid::new_v4().to_string();
        let prov_str = serde_json::to_string(&provenance)?;
        let expires_str = input.expires_at.map(|d| d.to_rfc3339());

        self.storage.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO memories
                 (id, project_id, memory_type, title, content, provenance_json, confidence, status,
                  success_count, failure_count, token_estimate, content_hash, embedding_blob, created_at, updated_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    &id,
                    input.project_id.as_deref(),
                    input.memory_type.as_str(),
                    &title,
                    &content,
                    &prov_str,
                    confidence,
                    input.status.as_str(),
                    token_est,
                    &content_hash,
                    emb_bytes.as_deref(),
                    &now_str,
                    &now_str,
                    expires_str.as_deref()
                ],
            )?;
            tx.execute(
                "INSERT INTO knowledge_versions (id, memory_id, version, title, content, confidence, status, created_at)
                 VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7)",
                params![
                    Uuid::new_v4().to_string(),
                    &id,
                    &title,
                    &content,
                    confidence,
                    input.status.as_str(),
                    &now_str
                ],
            )?;
            tx.commit()?;
            Ok(())
        })?;

        self.storage.log_audit(
            input.project_id.as_deref(),
            "memory_engine",
            "insert",
            "memories",
            &id,
            None,
            Some(&serde_json::json!({
                "type": input.memory_type.as_str(),
                "title": title,
                "status": input.status.as_str(),
                "confidence": confidence,
            })),
        )?;

        Ok((
            MemoryRecord {
                id,
                project_id: input.project_id,
                memory_type: input.memory_type,
                title,
                content,
                provenance_json: provenance,
                confidence,
                status: input.status,
                success_count: 0,
                failure_count: 0,
                token_estimate: token_est,
                content_hash,
                created_at: now,
                updated_at: now,
                expires_at: input.expires_at,
            },
            true,
        ))
    }

    pub fn find_by_hash(
        &self,
        project_id: Option<&str>,
        hash: &str,
    ) -> Result<Option<MemoryRecord>> {
        self.storage.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, project_id, memory_type, title, content, provenance_json, confidence, status,
                        success_count, failure_count, token_estimate, content_hash, created_at, updated_at, expires_at
                 FROM memories
                 WHERE content_hash = ?1 AND ((?2 IS NULL AND project_id IS NULL) OR project_id = ?2)
                 LIMIT 1",
            )?;
            stmt.query_row(params![hash, project_id], Self::row_to_memory)
                .optional()
                .map_err(Into::into)
        })
    }

    pub fn get(&self, id: &str) -> Result<MemoryRecord> {
        self.storage.with_conn(|conn| {
            conn.query_row(
                "SELECT id, project_id, memory_type, title, content, provenance_json, confidence, status,
                        success_count, failure_count, token_estimate, content_hash, created_at, updated_at, expires_at
                 FROM memories WHERE id = ?1",
                params![id],
                Self::row_to_memory,
            )
            .optional()?
            .ok_or_else(|| AdaptiveMindError::NotFound(format!("memory {id}")))
        })
    }

    pub fn get_embedding(&self, id: &str) -> Result<Option<Vec<f32>>> {
        self.storage.with_conn(|conn| {
            let blob: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT embedding_blob FROM memories WHERE id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            Ok(blob.map(|b| decode_f32_vec(&b)))
        })
    }

    pub fn list_scoped(
        &self,
        project_id: Option<&str>,
        include_global: bool,
        memory_type: Option<MemoryType>,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>> {
        self.storage.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, project_id, memory_type, title, content, provenance_json, confidence, status,
                        success_count, failure_count, token_estimate, content_hash, created_at, updated_at, expires_at
                 FROM memories WHERE 1=1",
            );
            let mut bind_params: Vec<rusqlite::types::Value> = Vec::new();
            match (project_id, include_global) {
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
            if let Some(mt) = memory_type {
                sql.push_str(" AND memory_type = ?");
                bind_params.push(mt.as_str().to_string().into());
            }
            sql.push_str(" ORDER BY updated_at DESC LIMIT ?");
            bind_params.push((limit as i64).into());

            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind_params), Self::row_to_memory)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn update_status_and_confidence(
        &self,
        id: &str,
        status: KnowledgeStatus,
        confidence: f64,
        reason: &str,
    ) -> Result<MemoryRecord> {
        let before = self.get(id)?;
        let conf = confidence.clamp(0.0, 1.0);
        let now_str = Utc::now().to_rfc3339();
        self.storage.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let next_ver: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(version), 0) + 1 FROM knowledge_versions WHERE memory_id = ?1",
                    params![id],
                    |r| r.get(0),
                )
                .unwrap_or(1);
            tx.execute(
                "UPDATE memories SET status = ?1, confidence = ?2, updated_at = ?3 WHERE id = ?4",
                params![status.as_str(), conf, &now_str, id],
            )?;
            tx.execute(
                "INSERT INTO knowledge_versions (id, memory_id, version, title, content, confidence, status, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    Uuid::new_v4().to_string(),
                    id,
                    next_ver,
                    &before.title,
                    &before.content,
                    conf,
                    status.as_str(),
                    &now_str
                ],
            )?;
            tx.commit()?;
            Ok(())
        })?;
        self.storage.log_audit(
            before.project_id.as_deref(),
            "memory_engine",
            "status_update",
            "memories",
            id,
            Some(&serde_json::json!({"status": before.status.as_str(), "confidence": before.confidence})),
            Some(&serde_json::json!({"status": status.as_str(), "confidence": conf, "reason": reason})),
        )?;
        self.get(id)
    }

    pub fn invalidate(&self, id: &str, reason: &str) -> Result<MemoryRecord> {
        self.update_status_and_confidence(id, KnowledgeStatus::Stale, 0.15, reason)
    }

    pub fn record_outcome(&self, id: &str, success: bool) -> Result<MemoryRecord> {
        let now_str = Utc::now().to_rfc3339();
        self.storage.with_conn(|conn| {
            if success {
                conn.execute(
                    "UPDATE memories
                     SET success_count = success_count + 1,
                         confidence = MIN(0.99, confidence + 0.03),
                         updated_at = ?1
                     WHERE id = ?2",
                    params![&now_str, id],
                )?;
            } else {
                conn.execute(
                    "UPDATE memories
                     SET failure_count = failure_count + 1,
                         confidence = MAX(0.05, confidence - 0.08),
                         updated_at = ?1
                     WHERE id = ?2",
                    params![&now_str, id],
                )?;
            }
            Ok(())
        })?;
        self.get(id)
    }

    pub fn list_versions(&self, memory_id: &str) -> Result<Vec<KnowledgeVersion>> {
        self.storage.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, memory_id, version, title, content, confidence, status, created_at
                 FROM knowledge_versions WHERE memory_id = ?1 ORDER BY version DESC",
            )?;
            let rows = stmt
                .query_map(params![memory_id], |r| {
                    Ok(KnowledgeVersion {
                        id: r.get(0)?,
                        memory_id: r.get(1)?,
                        version: r.get(2)?,
                        title: r.get(3)?,
                        content: r.get(4)?,
                        confidence: r.get(5)?,
                        status: r
                            .get::<_, String>(6)?
                            .parse()
                            .unwrap_or(KnowledgeStatus::Observation),
                        created_at: parse_dt(&r.get::<_, String>(7)?),
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    /// Rolls a memory back to an earlier snapshot stored in `knowledge_versions`.
    pub fn rollback_to_version(&self, memory_id: &str, version: i64) -> Result<MemoryRecord> {
        let versions = self.list_versions(memory_id)?;
        let target = versions
            .into_iter()
            .find(|v| v.version == version)
            .ok_or_else(|| {
                AdaptiveMindError::NotFound(format!("memory {memory_id} version {version}"))
            })?;
        let now_str = Utc::now().to_rfc3339();
        let new_hash = hash_text(&format!(
            "{}|{}",
            target.title.to_lowercase(),
            target.content
        ));
        self.storage.with_conn(|conn| {
            conn.execute(
                "UPDATE memories
                 SET title = ?1, content = ?2, confidence = ?3, status = ?4, content_hash = ?5, updated_at = ?6
                 WHERE id = ?7",
                params![
                    &target.title,
                    &target.content,
                    target.confidence,
                    target.status.as_str(),
                    &new_hash,
                    &now_str,
                    memory_id
                ],
            )?;
            Ok(())
        })?;
        self.storage.log_audit(
            None,
            "memory_engine",
            "rollback",
            "memories",
            memory_id,
            None,
            Some(&serde_json::json!({"rolled_back_to_version": version})),
        )?;
        self.get(memory_id)
    }
}

pub fn encode_f32_vec(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for &f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

pub fn decode_f32_vec(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}
