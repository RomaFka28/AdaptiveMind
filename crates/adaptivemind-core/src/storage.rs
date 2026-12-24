use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use crate::error::{AdaptiveMindError, Result};
use crate::types::{parse_dt, Project, SystemStats};

const MIGRATION_0001: &str = include_str!("../../../migrations/0001_initial.sql");
const MIGRATION_0002: &str = include_str!("../../../migrations/0002_swm_upgrade.sql");

#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
    db_path: Option<PathBuf>,
}

impl Storage {
    /// Opens (or creates) a SQLite database on disk, configures WAL & foreign keys,
    /// and applies pending schema migrations transactionally.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: Some(path.to_path_buf()),
        };
        storage.configure_and_migrate()?;
        Ok(storage)
    }

    /// Opens an isolated in-memory SQLite database (primarily for tests and ephemeral benchmarks).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: None,
        };
        storage.configure_and_migrate()?;
        Ok(storage)
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    pub fn with_conn<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|_| AdaptiveMindError::Conflict("storage mutex poisoned".into()))?;
        f(&guard)
    }

    pub fn with_conn_mut<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&mut Connection) -> Result<T>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AdaptiveMindError::Conflict("storage mutex poisoned".into()))?;
        f(&mut guard)
    }

    fn configure_and_migrate(&self) -> Result<()> {
        self.with_conn_mut(|conn| {
            conn.pragma_update(None, "foreign_keys", "ON")?;
            conn.pragma_update(None, "busy_timeout", 5000)?;
            // WAL + synchronous=NORMAL gives safe, orders-of-magnitude faster batched writes.
            let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
                row.get::<_, String>(0)
            });
            conn.pragma_update(None, "synchronous", "NORMAL")?;
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (
                    version TEXT PRIMARY KEY NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )?;

            let applied: Option<String> = conn
                .query_row(
                    "SELECT version FROM schema_migrations WHERE version = ?1",
                    params!["0001_initial"],
                    |row| row.get(0),
                )
                .optional()?;

            if applied.is_none() {
                let tx = conn.transaction()?;
                tx.execute_batch(MIGRATION_0001)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                    params!["0001_initial", Utc::now().to_rfc3339()],
                )?;
                tx.commit()?;
            }

            let applied_0002: Option<String> = conn
                .query_row(
                    "SELECT version FROM schema_migrations WHERE version = ?1",
                    params!["0002_swm_upgrade"],
                    |row| row.get(0),
                )
                .optional()?;

            if applied_0002.is_none() {
                let tx = conn.transaction()?;
                tx.execute_batch(MIGRATION_0002)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                    params!["0002_swm_upgrade", Utc::now().to_rfc3339()],
                )?;
                tx.commit()?;
            }
            Ok(())
        })
    }

    pub fn ensure_project(&self, name: &str, root_path: &Path) -> Result<Project> {
        let canonical = root_path
            .canonicalize()
            .unwrap_or_else(|_| root_path.to_path_buf());
        let root_str = canonical.to_string_lossy().to_string();

        self.with_conn(|conn| {
            if let Some(existing) = conn
                .query_row(
                    "SELECT id, name, root_path, created_at, updated_at FROM projects WHERE root_path = ?1",
                    params![&root_str],
                    |row| {
                        Ok(Project {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            root_path: row.get(2)?,
                            created_at: parse_dt(&row.get::<_, String>(3)?),
                            updated_at: parse_dt(&row.get::<_, String>(4)?),
                        })
                    },
                )
                .optional()?
            {
                return Ok(existing);
            }

            let id = Uuid::new_v4().to_string();
            let now = Utc::now();
            let now_str = now.to_rfc3339();
            conn.execute(
                "INSERT INTO projects (id, name, root_path, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&id, name, &root_str, &now_str, &now_str],
            )?;
            Ok(Project {
                id,
                name: name.to_string(),
                root_path: root_str,
                created_at: now,
                updated_at: now,
            })
        })
    }

    pub fn get_project_by_root(&self, root_path: &Path) -> Result<Option<Project>> {
        let canonical = root_path
            .canonicalize()
            .unwrap_or_else(|_| root_path.to_path_buf());
        let root_str = canonical.to_string_lossy().to_string();
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, root_path, created_at, updated_at FROM projects WHERE root_path = ?1",
                params![&root_str],
                |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        root_path: row.get(2)?,
                        created_at: parse_dt(&row.get::<_, String>(3)?),
                        updated_at: parse_dt(&row.get::<_, String>(4)?),
                    })
                },
            )
            .optional()
            .map_err(Into::into)
        })
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, root_path, created_at, updated_at FROM projects ORDER BY updated_at DESC",
            )?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(Project {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        root_path: row.get(2)?,
                        created_at: parse_dt(&row.get::<_, String>(3)?),
                        updated_at: parse_dt(&row.get::<_, String>(4)?),
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn log_audit(
        &self,
        project_id: Option<&str>,
        actor: &str,
        action: &str,
        target_table: &str,
        target_id: &str,
        before: Option<&serde_json::Value>,
        after: Option<&serde_json::Value>,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        let before_s = before.map(|v| v.to_string());
        let after_s = after.map(|v| v.to_string());
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO audit_log (id, project_id, actor, action, target_table, target_id, before_json, after_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, project_id, actor, action, target_table, target_id, before_s, after_s, now],
            )?;
            Ok(())
        })
    }

    /// Creates a consistent backup snapshot using SQLite `VACUUM INTO`.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        if dest.exists() {
            fs::remove_file(dest)?;
        }
        let dest_str = dest.to_string_lossy().replace('\'', "''");
        self.with_conn(|conn| {
            conn.execute_batch(&format!("VACUUM INTO '{dest_str}';"))?;
            Ok(())
        })
    }

    /// Checks SQLite integrity and FTS5 availability.
    pub fn integrity_check(&self) -> Result<(bool, String)> {
        self.with_conn(|conn| {
            let msg: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            let fts_ok = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='memories_fts'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map(|c| c > 0)
                .unwrap_or(false);
            Ok((
                msg == "ok" && fts_ok,
                format!("integrity={msg}, fts5={fts_ok}"),
            ))
        })
    }

    pub fn stats(&self, project_id: Option<&str>) -> Result<SystemStats> {
        let db_size_bytes = self
            .db_path
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        self.with_conn(|conn| {
            let count_global = |sql: &str| -> i64 {
                conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0)
            };
            let count_scoped = |sql: &str, pid: &str| -> i64 {
                conn.query_row(sql, params![pid], |r| r.get::<_, i64>(0))
                    .unwrap_or(0)
            };

            let (sessions, observations, memories_total, memories_verified, memories_negative, memories_stale, world_entities, world_relations, world_transitions, skills_total, skills_active, skill_runs_total, total_in, total_out, total_cached) =
                if let Some(pid) = project_id {
                    let s = count_scoped("SELECT count(*) FROM sessions WHERE project_id = ?1", pid);
                    let o = count_scoped("SELECT count(*) FROM observations WHERE project_id = ?1", pid);
                    let mt = count_scoped("SELECT count(*) FROM memories WHERE project_id = ?1 OR project_id IS NULL", pid);
                    let mv = count_scoped("SELECT count(*) FROM memories WHERE (project_id = ?1 OR project_id IS NULL) AND status = 'verified'", pid);
                    let mn = count_scoped("SELECT count(*) FROM memories WHERE (project_id = ?1 OR project_id IS NULL) AND memory_type = 'negative'", pid);
                    let ms = count_scoped("SELECT count(*) FROM memories WHERE (project_id = ?1 OR project_id IS NULL) AND status = 'stale'", pid);
                    let we = count_scoped("SELECT count(*) FROM world_entities WHERE project_id = ?1", pid);
                    let wr = count_scoped("SELECT count(*) FROM world_relations WHERE project_id = ?1", pid);
                    let wt = count_scoped("SELECT count(*) FROM world_transitions WHERE project_id = ?1", pid);
                    let st = count_scoped("SELECT count(*) FROM skills WHERE project_id = ?1 OR project_id IS NULL", pid);
                    let sa = count_scoped("SELECT count(*) FROM skills WHERE (project_id = ?1 OR project_id IS NULL) AND lifecycle_state = 'active'", pid);
                    let sr = count_scoped("SELECT COALESCE(SUM(success_count + failure_count), 0) FROM skills WHERE project_id = ?1 OR project_id IS NULL", pid);
                    let (tin, tout, tcache) = conn
                        .query_row(
                            "SELECT COALESCE(SUM(input_tokens),0), COALESCE(SUM(output_tokens),0), COALESCE(SUM(cached_tokens),0) FROM sessions WHERE project_id = ?1",
                            params![pid],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .unwrap_or((0, 0, 0));
                    (s, o, mt, mv, mn, ms, we, wr, wt, st, sa, sr, tin, tout, tcache)
                } else {
                    let s = count_global("SELECT count(*) FROM sessions");
                    let o = count_global("SELECT count(*) FROM observations");
                    let mt = count_global("SELECT count(*) FROM memories");
                    let mv = count_global("SELECT count(*) FROM memories WHERE status = 'verified'");
                    let mn = count_global("SELECT count(*) FROM memories WHERE memory_type = 'negative'");
                    let ms = count_global("SELECT count(*) FROM memories WHERE status = 'stale'");
                    let we = count_global("SELECT count(*) FROM world_entities");
                    let wr = count_global("SELECT count(*) FROM world_relations");
                    let wt = count_global("SELECT count(*) FROM world_transitions");
                    let st = count_global("SELECT count(*) FROM skills");
                    let sa = count_global("SELECT count(*) FROM skills WHERE lifecycle_state = 'active'");
                    let sr = count_global("SELECT COALESCE(SUM(success_count + failure_count), 0) FROM skills");
                    let (tin, tout, tcache) = conn
                        .query_row(
                            "SELECT COALESCE(SUM(input_tokens),0), COALESCE(SUM(output_tokens),0), COALESCE(SUM(cached_tokens),0) FROM sessions",
                            [],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .unwrap_or((0, 0, 0));
                    (s, o, mt, mv, mn, ms, we, wr, wt, st, sa, sr, tin, tout, tcache)
                };

            let skill_ratio = if skill_runs_total + observations > 0 {
                skill_runs_total as f64 / (skill_runs_total + observations) as f64
            } else {
                0.0
            };

            Ok(SystemStats {
                projects: count_global("SELECT count(*) FROM projects"),
                sessions,
                observations,
                memories_total,
                memories_verified,
                memories_negative,
                memories_stale,
                world_entities,
                world_relations,
                world_transitions,
                skills_total,
                skills_active,
                skill_runs_total,
                skill_ratio,
                audit_entries: count_global("SELECT count(*) FROM audit_log"),
                db_size_bytes,
                total_input_tokens: total_in,
                total_output_tokens: total_out,
                total_cached_tokens: total_cached,
            })
        })
    }

    pub fn export_bundle(&self, project_id: Option<&str>) -> Result<ExportBundle> {
        self.with_conn(|conn| {
            let mut projects = Vec::new();
            let mut stmt = conn.prepare("SELECT id, name, root_path, created_at, updated_at FROM projects")?;
            let p_rows = stmt.query_map([], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "root_path": r.get::<_, String>(2)?,
                    "created_at": r.get::<_, String>(3)?,
                    "updated_at": r.get::<_, String>(4)?,
                }))
            })?;
            for row in p_rows {
                let v = row?;
                if project_id.is_none() || v["id"].as_str() == project_id {
                    projects.push(v);
                }
            }

            let mut memories = Vec::new();
            let mut mstmt = conn.prepare(
                "SELECT id, project_id, memory_type, title, content, provenance_json, confidence, status,
                        success_count, failure_count, token_estimate, content_hash, created_at, updated_at, expires_at
                 FROM memories",
            )?;
            let m_rows = mstmt.query_map([], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, String>(0)?,
                    "project_id": r.get::<_, Option<String>>(1)?,
                    "memory_type": r.get::<_, String>(2)?,
                    "title": r.get::<_, String>(3)?,
                    "content": r.get::<_, String>(4)?,
                    "provenance_json": r.get::<_, String>(5)?,
                    "confidence": r.get::<_, f64>(6)?,
                    "status": r.get::<_, String>(7)?,
                    "success_count": r.get::<_, i64>(8)?,
                    "failure_count": r.get::<_, i64>(9)?,
                    "token_estimate": r.get::<_, i64>(10)?,
                    "content_hash": r.get::<_, String>(11)?,
                    "created_at": r.get::<_, String>(12)?,
                    "updated_at": r.get::<_, String>(13)?,
                    "expires_at": r.get::<_, Option<String>>(14)?,
                }))
            })?;
            for row in m_rows {
                let v = row?;
                if project_id.is_none()
                    || v["project_id"].as_str() == project_id
                    || v["project_id"].is_null()
                {
                    memories.push(v);
                }
            }

            Ok(ExportBundle {
                schema_version: "0001_initial".to_string(),
                exported_at: Utc::now().to_rfc3339(),
                projects,
                memories,
            })
        })
    }

    pub fn import_bundle(&self, bundle: &ExportBundle) -> Result<usize> {
        let mut imported = 0usize;
        self.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            for p in &bundle.projects {
                tx.execute(
                    "INSERT OR IGNORE INTO projects (id, name, root_path, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        p["id"].as_str().unwrap_or(""),
                        p["name"].as_str().unwrap_or("imported"),
                        p["root_path"].as_str().unwrap_or(""),
                        p["created_at"].as_str().unwrap_or(&Utc::now().to_rfc3339()),
                        p["updated_at"].as_str().unwrap_or(&Utc::now().to_rfc3339()),
                    ],
                )?;
            }
            for m in &bundle.memories {
                let changed = tx.execute(
                    "INSERT OR IGNORE INTO memories
                     (id, project_id, memory_type, title, content, provenance_json, confidence, status,
                      success_count, failure_count, token_estimate, content_hash, created_at, updated_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        m["id"].as_str().unwrap_or(""),
                        m["project_id"].as_str(),
                        m["memory_type"].as_str().unwrap_or("semantic"),
                        m["title"].as_str().unwrap_or(""),
                        m["content"].as_str().unwrap_or(""),
                        m["provenance_json"].as_str().unwrap_or("{}"),
                        m["confidence"].as_f64().unwrap_or(0.5),
                        m["status"].as_str().unwrap_or("observation"),
                        m["success_count"].as_i64().unwrap_or(0),
                        m["failure_count"].as_i64().unwrap_or(0),
                        m["token_estimate"].as_i64().unwrap_or(0),
                        m["content_hash"].as_str().unwrap_or(""),
                        m["created_at"].as_str().unwrap_or(&Utc::now().to_rfc3339()),
                        m["updated_at"].as_str().unwrap_or(&Utc::now().to_rfc3339()),
                        m["expires_at"].as_str(),
                    ],
                )?;
                imported += changed;
            }
            tx.commit()?;
            Ok(imported)
        })
    }

    /// Restores a database file from a backup snapshot.
    pub fn restore_from_file(backup_path: &Path, target_db_path: &Path) -> Result<()> {
        if !backup_path.exists() {
            return Err(AdaptiveMindError::NotFound(format!(
                "backup file not found: {}",
                backup_path.display()
            )));
        }
        if let Some(parent) = target_db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::copy(backup_path, target_db_path)?;
        Ok(())
    }

    /// Prunes old transient/archived records older than `retention_days`.
    /// Never deletes verified/observation/hypothesis memories or skills.
    pub fn prune_old_data(&self, retention_days: u32) -> Result<PruneReport> {
        let cutoff = (Utc::now() - chrono::Duration::days(retention_days as i64)).to_rfc3339();
        self.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            let observations_deleted = tx.execute(
                "DELETE FROM observations WHERE created_at < ?1",
                params![&cutoff],
            )?;
            let audit_entries_deleted = tx.execute(
                "DELETE FROM audit_log WHERE created_at < ?1",
                params![&cutoff],
            )?;
            let archived_memories_deleted = tx.execute(
                "DELETE FROM memories WHERE status = 'archived' AND updated_at < ?1",
                params![&cutoff],
            )?;
            let removed_entities_deleted = tx.execute(
                "DELETE FROM world_entities WHERE status = 'removed' AND updated_at < ?1",
                params![&cutoff],
            )?;
            let sessions_deleted = tx.execute(
                "DELETE FROM sessions WHERE status != 'active' AND COALESCE(ended_at, started_at) < ?1",
                params![&cutoff],
            )?;
            tx.commit()?;
            Ok(PruneReport {
                observations_deleted,
                audit_entries_deleted,
                archived_memories_deleted,
                sessions_deleted,
                removed_entities_deleted,
            })
        })
    }

    /// Deletes a single project and its associated audit log entries.
    /// Foreign key cascades remove project-scoped sessions, observations, memories,
    /// world entities/relations/transitions, and skills while preserving global records.
    pub fn delete_project(&self, project_id: &str) -> Result<bool> {
        self.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM audit_log WHERE project_id = ?1",
                params![project_id],
            )?;
            let rows = tx.execute("DELETE FROM projects WHERE id = ?1", params![project_id])?;
            tx.commit()?;
            Ok(rows > 0)
        })
    }

    /// Deletes all registered projects whose `root_path` no longer exists on disk.
    pub fn prune_missing_projects(&self) -> Result<Vec<String>> {
        let projects = self.list_projects()?;
        let mut deleted = Vec::new();
        for p in projects {
            if !Path::new(&p.root_path).exists() && self.delete_project(&p.id)? {
                deleted.push(format!("{} ({})", p.name, p.root_path));
            }
        }
        Ok(deleted)
    }

    /// Checkpoints the WAL and vacuums the SQLite database file.
    pub fn vacuum(&self) -> Result<()> {
        self.with_conn(|conn| {
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
            Ok(())
        })
    }

    /// Resets all stored knowledge/events (keeps schema migrations intact).
    pub fn reset_all(&self) -> Result<()> {
        self.with_conn_mut(|conn| {
            let tx = conn.transaction()?;
            tx.execute_batch(
                "DELETE FROM audit_log;
                 DELETE FROM knowledge_versions;
                 DELETE FROM skills;
                 DELETE FROM world_transitions;
                 DELETE FROM world_relations;
                 DELETE FROM world_entities;
                 DELETE FROM memories;
                 DELETE FROM observations;
                 DELETE FROM sessions;
                 DELETE FROM projects;",
            )?;
            tx.commit()?;
            Ok(())
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PruneReport {
    pub observations_deleted: usize,
    pub audit_entries_deleted: usize,
    pub archived_memories_deleted: usize,
    pub sessions_deleted: usize,
    pub removed_entities_deleted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportBundle {
    pub schema_version: String,
    pub exported_at: String,
    pub projects: Vec<serde_json::Value>,
    pub memories: Vec<serde_json::Value>,
}
