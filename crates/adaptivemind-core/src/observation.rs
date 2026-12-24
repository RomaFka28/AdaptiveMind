use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Result;
use crate::security::{redact_json, redact_secrets};
use crate::storage::Storage;
use crate::types::{hash_text, parse_dt, Observation, ObservationOutcome, Session};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewObservation {
    pub session_id: String,
    pub project_id: String,
    pub kind: String,
    pub tool_name: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub payload_json: serde_json::Value,
    pub outcome: ObservationOutcome,
}

#[derive(Clone)]
pub struct ObservationEngine {
    storage: Storage,
}

impl ObservationEngine {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    pub fn start_session(
        &self,
        project_id: &str,
        agent_name: &str,
        task_summary: &str,
    ) -> Result<Session> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let clean_summary = redact_secrets(task_summary);
        self.storage.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions (id, project_id, agent_name, task_summary, started_at, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'active')",
                params![id, project_id, agent_name, clean_summary, now_str],
            )?;
            Ok(())
        })?;
        Ok(Session {
            id,
            project_id: project_id.to_string(),
            agent_name: agent_name.to_string(),
            task_summary: clean_summary,
            started_at: now,
            ended_at: None,
            status: "active".to_string(),
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
        })
    }

    pub fn end_session(
        &self,
        session_id: &str,
        status: &str,
        input_tokens: Option<i64>,
        output_tokens: Option<i64>,
        cached_tokens: Option<i64>,
    ) -> Result<Session> {
        let valid_status = match status {
            "completed" | "failed" | "aborted" | "active" => status,
            _ => "completed",
        };
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        self.storage.with_conn(|conn| {
            conn.execute(
                "UPDATE sessions
                 SET ended_at = ?1,
                     status = ?2,
                     input_tokens = COALESCE(?3, input_tokens),
                     output_tokens = COALESCE(?4, output_tokens),
                     cached_tokens = COALESCE(?5, cached_tokens)
                 WHERE id = ?6",
                params![
                    now_str,
                    valid_status,
                    input_tokens,
                    output_tokens,
                    cached_tokens,
                    session_id
                ],
            )?;
            conn.query_row(
                "SELECT id, project_id, agent_name, task_summary, started_at, ended_at, status,
                        input_tokens, output_tokens, cached_tokens
                 FROM sessions WHERE id = ?1",
                params![session_id],
                |r| {
                    Ok(Session {
                        id: r.get(0)?,
                        project_id: r.get(1)?,
                        agent_name: r.get(2)?,
                        task_summary: r.get(3)?,
                        started_at: parse_dt(&r.get::<_, String>(4)?),
                        ended_at: r.get::<_, Option<String>>(5)?.map(|s| parse_dt(&s)),
                        status: r.get(6)?,
                        input_tokens: r.get(7)?,
                        output_tokens: r.get(8)?,
                        cached_tokens: r.get(9)?,
                    })
                },
            )
            .map_err(Into::into)
        })
    }

    /// Records an observation with secret redaction and BLAKE3 idempotency deduplication.
    /// Returns `(observation, inserted_new)`.
    pub fn record(
        &self,
        obs: NewObservation,
        max_per_session: usize,
    ) -> Result<(Observation, bool)> {
        let clean_cmd = obs.command.as_deref().map(redact_secrets);
        let clean_payload = redact_json(&obs.payload_json);
        let payload_str = serde_json::to_string(&clean_payload)?;

        let dedup_key = hash_text(&format!(
            "{}|{}|{}|{}|{}|{}",
            obs.session_id,
            obs.kind,
            obs.tool_name.as_deref().unwrap_or(""),
            clean_cmd.as_deref().unwrap_or(""),
            obs.exit_code.map(|c| c.to_string()).unwrap_or_default(),
            payload_str
        ));

        self.storage.with_conn(|conn| {
            if let Some(existing) = conn
                .query_row(
                    "SELECT id, session_id, project_id, kind, tool_name, command, exit_code, payload_json, outcome, created_at, content_hash
                     FROM observations WHERE session_id = ?1 AND content_hash = ?2",
                    params![&obs.session_id, &dedup_key],
                    |r| {
                        Ok(Observation {
                            id: r.get(0)?,
                            session_id: r.get(1)?,
                            project_id: r.get(2)?,
                            kind: r.get(3)?,
                            tool_name: r.get(4)?,
                            command: r.get(5)?,
                            exit_code: r.get(6)?,
                            payload_json: serde_json::from_str(&r.get::<_, String>(7)?)
                                .unwrap_or(serde_json::Value::Null),
                            outcome: r
                                .get::<_, String>(8)?
                                .parse()
                                .unwrap_or(ObservationOutcome::Neutral),
                            created_at: parse_dt(&r.get::<_, String>(9)?),
                            content_hash: r.get(10)?,
                        })
                    },
                )
                .optional()?
            {
                return Ok((existing, false));
            }

            // Bounded queue guard per session.
            let count: i64 = conn
                .query_row(
                    "SELECT count(*) FROM observations WHERE session_id = ?1",
                    params![&obs.session_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if count as usize >= max_per_session {
                conn.execute(
                    "DELETE FROM observations WHERE id IN (
                        SELECT id FROM observations WHERE session_id = ?1 ORDER BY created_at ASC LIMIT 1
                    )",
                    params![&obs.session_id],
                )?;
            }

            let id = Uuid::new_v4().to_string();
            let now = Utc::now();
            let now_str = now.to_rfc3339();
            conn.execute(
                "INSERT INTO observations (id, session_id, project_id, kind, tool_name, command, exit_code, payload_json, outcome, created_at, content_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    &id,
                    &obs.session_id,
                    &obs.project_id,
                    &obs.kind,
                    obs.tool_name.as_deref(),
                    clean_cmd.as_deref(),
                    obs.exit_code,
                    &payload_str,
                    obs.outcome.as_str(),
                    &now_str,
                    &dedup_key
                ],
            )?;

            Ok((
                Observation {
                    id,
                    session_id: obs.session_id,
                    project_id: obs.project_id,
                    kind: obs.kind,
                    tool_name: obs.tool_name,
                    command: clean_cmd,
                    exit_code: obs.exit_code,
                    payload_json: clean_payload,
                    outcome: obs.outcome,
                    created_at: now,
                    content_hash: dedup_key,
                },
                true,
            ))
        })
    }

    pub fn list_for_session(&self, session_id: &str) -> Result<Vec<Observation>> {
        self.storage.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, project_id, kind, tool_name, command, exit_code, payload_json, outcome, created_at, content_hash
                 FROM observations WHERE session_id = ?1 ORDER BY created_at ASC",
            )?;
            let rows = stmt
                .query_map(params![session_id], |r| {
                    Ok(Observation {
                        id: r.get(0)?,
                        session_id: r.get(1)?,
                        project_id: r.get(2)?,
                        kind: r.get(3)?,
                        tool_name: r.get(4)?,
                        command: r.get(5)?,
                        exit_code: r.get(6)?,
                        payload_json: serde_json::from_str(&r.get::<_, String>(7)?)
                            .unwrap_or(serde_json::Value::Null),
                        outcome: r
                            .get::<_, String>(8)?
                            .parse()
                            .unwrap_or(ObservationOutcome::Neutral),
                        created_at: parse_dt(&r.get::<_, String>(9)?),
                        content_hash: r.get(10)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn list_recent_for_project(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<Observation>> {
        self.storage.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, session_id, project_id, kind, tool_name, command, exit_code, payload_json, outcome, created_at, content_hash
                 FROM observations WHERE project_id = ?1 ORDER BY created_at DESC LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![project_id, limit as i64], |r| {
                    Ok(Observation {
                        id: r.get(0)?,
                        session_id: r.get(1)?,
                        project_id: r.get(2)?,
                        kind: r.get(3)?,
                        tool_name: r.get(4)?,
                        command: r.get(5)?,
                        exit_code: r.get(6)?,
                        payload_json: serde_json::from_str(&r.get::<_, String>(7)?)
                            .unwrap_or(serde_json::Value::Null),
                        outcome: r
                            .get::<_, String>(8)?
                            .parse()
                            .unwrap_or(ObservationOutcome::Neutral),
                        created_at: parse_dt(&r.get::<_, String>(9)?),
                        content_hash: r.get(10)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn ensure_latest_session(&self, project_id: &str, agent_name: &str) -> Result<Session> {
        let existing = self.storage.with_conn(|conn| {
            conn.query_row(
                "SELECT id, project_id, agent_name, task_summary, started_at, ended_at, status,
                        input_tokens, output_tokens, cached_tokens
                 FROM sessions WHERE project_id = ?1 AND status = 'active'
                 ORDER BY started_at DESC LIMIT 1",
                params![project_id],
                |r| {
                    Ok(Session {
                        id: r.get(0)?,
                        project_id: r.get(1)?,
                        agent_name: r.get(2)?,
                        task_summary: r.get(3)?,
                        started_at: parse_dt(&r.get::<_, String>(4)?),
                        ended_at: r.get::<_, Option<String>>(5)?.map(|s| parse_dt(&s)),
                        status: r.get(6)?,
                        input_tokens: r.get(7)?,
                        output_tokens: r.get(8)?,
                        cached_tokens: r.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
        })?;
        match existing {
            Some(s) => Ok(s),
            None => self.start_session(project_id, agent_name, "auto-created hook session"),
        }
    }
}
