use chrono::Utc;
use regex::Regex;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use uuid::Uuid;

use crate::error::{AdaptiveMindError, Result};
use crate::security::guard_path_within;
use crate::storage::Storage;
use crate::types::{hash_bytes, parse_dt, EntityKind, WorldEntity, WorldRelation, WorldTransition};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub files_scanned: usize,
    pub files_updated: usize,
    pub files_unchanged: usize,
    pub dependencies_found: usize,
    pub symbols_found: usize,
    pub git_rev: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwmPrediction {
    pub action: String,
    pub predicted_outcome: String, // "likely_success" | "likely_failure" | "mixed" | "unknown"
    pub confidence: f64,
    pub success_count: i64,
    pub failure_count: i64,
    pub pass_pow_4: f64,
    pub preconditions: Vec<String>,
    pub known_pitfalls: Vec<String>,
    pub exception_hints: Vec<String>,
    pub reward_criteria: Vec<String>,
    pub matching_skills: Vec<String>,
}

#[derive(Clone)]
pub struct WorldModelEngine {
    storage: Storage,
}

impl WorldModelEngine {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    fn row_to_entity(r: &Row<'_>) -> rusqlite::Result<WorldEntity> {
        Ok(WorldEntity {
            id: r.get(0)?,
            project_id: r.get(1)?,
            kind: r.get::<_, String>(2)?.parse().unwrap_or(EntityKind::File),
            canonical_key: r.get(3)?,
            name: r.get(4)?,
            state_json: serde_json::from_str(&r.get::<_, String>(5)?)
                .unwrap_or(serde_json::json!({})),
            file_path: r.get(6)?,
            content_hash: r.get(7)?,
            git_rev: r.get(8)?,
            confidence: r.get(9)?,
            status: r.get(10)?,
            updated_at: parse_dt(&r.get::<_, String>(11)?),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_entity(
        &self,
        project_id: &str,
        kind: EntityKind,
        canonical_key: &str,
        name: &str,
        state_json: serde_json::Value,
        file_path: Option<&str>,
        content_hash: Option<&str>,
        git_rev: Option<&str>,
        confidence: f64,
    ) -> Result<WorldEntity> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let state_str = serde_json::to_string(&state_json)?;
        let conf = confidence.clamp(0.0, 1.0);

        self.storage.with_conn(|conn| {
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM world_entities WHERE project_id = ?1 AND kind = ?2 AND canonical_key = ?3",
                    params![project_id, kind.as_str(), canonical_key],
                    |r| r.get(0),
                )
                .optional()?;

            let id = if let Some(eid) = existing {
                conn.execute(
                    "UPDATE world_entities
                     SET name = ?1, state_json = ?2, file_path = ?3, content_hash = ?4, git_rev = ?5,
                         confidence = ?6, status = 'active', updated_at = ?7
                     WHERE id = ?8",
                    params![name, &state_str, file_path, content_hash, git_rev, conf, &now_str, &eid],
                )?;
                eid
            } else {
                let eid = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO world_entities
                     (id, project_id, kind, canonical_key, name, state_json, file_path, content_hash, git_rev, confidence, status, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active', ?11)",
                    params![
                        &eid,
                        project_id,
                        kind.as_str(),
                        canonical_key,
                        name,
                        &state_str,
                        file_path,
                        content_hash,
                        git_rev,
                        conf,
                        &now_str
                    ],
                )?;
                eid
            };

            conn.query_row(
                "SELECT id, project_id, kind, canonical_key, name, state_json, file_path, content_hash, git_rev, confidence, status, updated_at
                 FROM world_entities WHERE id = ?1",
                params![&id],
                Self::row_to_entity,
            )
            .map_err(Into::into)
        })
    }

    pub fn upsert_relation(
        &self,
        project_id: &str,
        source_id: &str,
        target_id: &str,
        relation_type: &str,
        metadata_json: serde_json::Value,
        confidence: f64,
    ) -> Result<WorldRelation> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let meta_str = serde_json::to_string(&metadata_json)?;
        let conf = confidence.clamp(0.0, 1.0);
        self.storage.with_conn(|conn| {
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM world_relations WHERE project_id = ?1 AND source_id = ?2 AND target_id = ?3 AND relation_type = ?4",
                    params![project_id, source_id, target_id, relation_type],
                    |r| r.get(0),
                )
                .optional()?;
            let id = if let Some(rid) = existing {
                conn.execute(
                    "UPDATE world_relations SET metadata_json = ?1, confidence = ?2, updated_at = ?3 WHERE id = ?4",
                    params![&meta_str, conf, &now_str, &rid],
                )?;
                rid
            } else {
                let rid = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO world_relations (id, project_id, source_id, target_id, relation_type, metadata_json, confidence, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![&rid, project_id, source_id, target_id, relation_type, &meta_str, conf, &now_str],
                )?;
                rid
            };
            Ok(WorldRelation {
                id,
                project_id: project_id.to_string(),
                source_id: source_id.to_string(),
                target_id: target_id.to_string(),
                relation_type: relation_type.to_string(),
                metadata_json,
                confidence: conf,
                updated_at: now,
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_transition(
        &self,
        project_id: &str,
        entity_id: &str,
        action: &str,
        preconditions: serde_json::Value,
        expected_outcome: serde_json::Value,
        observed_outcome: serde_json::Value,
        succeeded: bool,
    ) -> Result<WorldTransition> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let pre_str = serde_json::to_string(&preconditions)?;
        let exp_str = serde_json::to_string(&expected_outcome)?;
        let obs_str = serde_json::to_string(&observed_outcome)?;
        let s_inc = if succeeded { 1 } else { 0 };
        let f_inc = if succeeded { 0 } else { 1 };

        self.storage.with_conn(|conn| {
            let existing: Option<(String, i64, i64)> = conn
                .query_row(
                    "SELECT id, success_count, failure_count FROM world_transitions
                     WHERE project_id = ?1 AND entity_id = ?2 AND action = ?3",
                    params![project_id, entity_id, action],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;

            let (id, sc, fc) = if let Some((tid, old_s, old_f)) = existing {
                conn.execute(
                    "UPDATE world_transitions
                     SET preconditions_json = ?1, expected_outcome_json = ?2, observed_outcome_json = ?3,
                         success_count = success_count + ?4, failure_count = failure_count + ?5, last_verified_at = ?6
                     WHERE id = ?7",
                    params![&pre_str, &exp_str, &obs_str, s_inc, f_inc, &now_str, &tid],
                )?;
                (tid, old_s + s_inc, old_f + f_inc)
            } else {
                let tid = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO world_transitions
                     (id, project_id, entity_id, action, preconditions_json, expected_outcome_json, observed_outcome_json, success_count, failure_count, last_verified_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![&tid, project_id, entity_id, action, &pre_str, &exp_str, &obs_str, s_inc, f_inc, &now_str],
                )?;
                (tid, s_inc, f_inc)
            };

            Ok(WorldTransition {
                id,
                project_id: project_id.to_string(),
                entity_id: entity_id.to_string(),
                action: action.to_string(),
                preconditions_json: preconditions,
                expected_outcome_json: expected_outcome,
                observed_outcome_json: observed_outcome,
                success_count: sc,
                failure_count: fc,
                last_verified_at: now,
            })
        })
    }

    pub fn query_entities(
        &self,
        project_id: &str,
        kind: Option<EntityKind>,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorldEntity>> {
        self.storage.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, project_id, kind, canonical_key, name, state_json, file_path, content_hash, git_rev, confidence, status, updated_at
                 FROM world_entities WHERE project_id = ?",
            );
            let mut bind: Vec<rusqlite::types::Value> = vec![project_id.to_string().into()];
            if let Some(k) = kind {
                sql.push_str(" AND kind = ?");
                bind.push(k.as_str().to_string().into());
            }
            if let Some(q) = query {
                if !q.trim().is_empty() {
                    sql.push_str(" AND (name LIKE ? OR canonical_key LIKE ? OR state_json LIKE ?)");
                    let pat = format!("%{}%", q.trim());
                    bind.push(pat.clone().into());
                    bind.push(pat.clone().into());
                    bind.push(pat.into());
                }
            }
            sql.push_str(" ORDER BY updated_at DESC LIMIT ?");
            bind.push((limit as i64).into());
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind), Self::row_to_entity)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn neighbors(
        &self,
        project_id: &str,
        entity_id: &str,
        max_hops: usize,
    ) -> Result<Vec<WorldEntity>> {
        let mut visited: HashSet<String> = HashSet::new();
        visited.insert(entity_id.to_string());
        let mut queue: VecDeque<(String, usize)> = VecDeque::new();
        queue.push_back((entity_id.to_string(), 0));
        let mut result_ids = Vec::new();

        self.storage.with_conn(|conn| {
            while let Some((cur, depth)) = queue.pop_front() {
                if depth >= max_hops {
                    continue;
                }
                let mut stmt = conn.prepare(
                    "SELECT target_id FROM world_relations WHERE project_id = ?1 AND source_id = ?2
                     UNION
                     SELECT source_id FROM world_relations WHERE project_id = ?1 AND target_id = ?2",
                )?;
                let nbrs: Vec<String> = stmt
                    .query_map(params![project_id, &cur], |r| r.get(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                for n in nbrs {
                    if visited.insert(n.clone()) {
                        result_ids.push(n.clone());
                        queue.push_back((n, depth + 1));
                    }
                }
            }

            let mut entities = Vec::new();
            for id in result_ids {
                if let Some(ent) = conn
                    .query_row(
                        "SELECT id, project_id, kind, canonical_key, name, state_json, file_path, content_hash, git_rev, confidence, status, updated_at
                         FROM world_entities WHERE id = ?1",
                        params![&id],
                        Self::row_to_entity,
                    )
                    .optional()?
                {
                    entities.push(ent);
                }
            }
            Ok(entities)
        })
    }

    pub fn list_transitions(
        &self,
        project_id: &str,
        entity_id: Option<&str>,
    ) -> Result<Vec<WorldTransition>> {
        self.storage.with_conn(|conn| {
            let (sql, bind): (&str, Vec<rusqlite::types::Value>) = if let Some(eid) = entity_id {
                (
                    "SELECT id, project_id, entity_id, action, preconditions_json, expected_outcome_json, observed_outcome_json, success_count, failure_count, last_verified_at
                     FROM world_transitions WHERE project_id = ? AND entity_id = ? ORDER BY last_verified_at DESC",
                    vec![project_id.to_string().into(), eid.to_string().into()],
                )
            } else {
                (
                    "SELECT id, project_id, entity_id, action, preconditions_json, expected_outcome_json, observed_outcome_json, success_count, failure_count, last_verified_at
                     FROM world_transitions WHERE project_id = ? ORDER BY last_verified_at DESC LIMIT 100",
                    vec![project_id.to_string().into()],
                )
            };
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind), |r| {
                    Ok(WorldTransition {
                        id: r.get(0)?,
                        project_id: r.get(1)?,
                        entity_id: r.get(2)?,
                        action: r.get(3)?,
                        preconditions_json: serde_json::from_str(&r.get::<_, String>(4)?)
                            .unwrap_or(serde_json::json!([])),
                        expected_outcome_json: serde_json::from_str(&r.get::<_, String>(5)?)
                            .unwrap_or(serde_json::json!({})),
                        observed_outcome_json: serde_json::from_str(&r.get::<_, String>(6)?)
                            .unwrap_or(serde_json::json!({})),
                        success_count: r.get(7)?,
                        failure_count: r.get(8)?,
                        last_verified_at: parse_dt(&r.get::<_, String>(9)?),
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn mark_entity_stale(&self, entity_id: &str) -> Result<()> {
        let now_str = Utc::now().to_rfc3339();
        self.storage.with_conn(|conn| {
            conn.execute(
                "UPDATE world_entities SET status = 'stale', updated_at = ?1 WHERE id = ?2",
                params![&now_str, entity_id],
            )?;
            Ok(())
        })
    }

    /// Incrementally scans a workspace directory, hashing files with BLAKE3, skipping unchanged
    /// files, and extracting basic manifest dependencies (Cargo.toml, package.json).
    pub fn scan_workspace(
        &self,
        project_id: &str,
        root: &Path,
        max_files: usize,
    ) -> Result<ScanReport> {
        if !root.exists() {
            return Err(AdaptiveMindError::NotFound(format!(
                "workspace root not found: {}",
                root.display()
            )));
        }
        let git_rev = read_git_head(root);
        let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        self.storage.with_conn(|conn| {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            Ok(())
        })?;
        let scan_res =
            self.scan_workspace_inner(project_id, root, &canonical_root, max_files, git_rev);
        match scan_res {
            Ok(report) => {
                self.storage.with_conn(|conn| {
                    conn.execute_batch("COMMIT")?;
                    Ok(())
                })?;
                Ok(report)
            }
            Err(err) => {
                let _ = self.storage.with_conn(|conn| {
                    let _ = conn.execute_batch("ROLLBACK");
                    Ok(())
                });
                Err(err)
            }
        }
    }

    fn scan_workspace_inner(
        &self,
        project_id: &str,
        root: &Path,
        canonical_root: &Path,
        max_files: usize,
        git_rev: Option<String>,
    ) -> Result<ScanReport> {
        let proj_entity = self.upsert_entity(
            project_id,
            EntityKind::Project,
            "project:root",
            root.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace"),
            serde_json::json!({"root": root.to_string_lossy()}),
            None,
            None,
            git_rev.as_deref(),
            1.0,
        )?;

        let mut report = ScanReport {
            files_scanned: 0,
            files_updated: 0,
            files_unchanged: 0,
            dependencies_found: 0,
            symbols_found: 0,
            git_rev: git_rev.clone(),
        };

        let mut visited_dirs: HashSet<PathBuf> = HashSet::new();
        visited_dirs.insert(canonical_root.to_path_buf());
        let mut seen_file_keys: HashSet<String> = HashSet::new();
        let mut hit_max_files = false;

        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if report.files_scanned >= max_files {
                hit_max_files = true;
                break;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if report.files_scanned >= max_files {
                    hit_max_files = true;
                    break;
                }
                if entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) {
                    continue;
                }
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if matches!(
                    name.as_str(),
                    ".git"
                        | "target"
                        | "node_modules"
                        | ".adaptivemind"
                        | "dist"
                        | "__pycache__"
                        | ".serena"
                        | ".superpowers"
                        | ".venv"
                        | "venv"
                        | ".next"
                        | "build"
                ) {
                    continue;
                }
                if path.is_dir() {
                    if let Ok(canon_dir) = path.canonicalize() {
                        if visited_dirs.insert(canon_dir) {
                            stack.push(path);
                        }
                    }
                    continue;
                }
                if !path.is_file() {
                    continue;
                }
                let Ok(safe_path) = guard_path_within(root, &path) else {
                    continue;
                };
                if fs::metadata(&safe_path)
                    .map(|m| m.len() > 2_000_000)
                    .unwrap_or(true)
                {
                    continue;
                }
                let Ok(bytes) = fs::read(&safe_path) else {
                    continue;
                };
                report.files_scanned += 1;
                let rel = safe_path
                    .strip_prefix(canonical_root)
                    .unwrap_or(&safe_path)
                    .to_string_lossy()
                    .replace('\\', "/");
                seen_file_keys.insert(rel.clone());
                let digest = hash_bytes(&bytes);

                let existing_hash: Option<String> = self.storage.with_conn(|conn| {
                    conn.query_row(
                        "SELECT content_hash FROM world_entities WHERE project_id = ?1 AND kind = 'file' AND canonical_key = ?2",
                        params![project_id, &rel],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(Into::into)
                })?;

                if existing_hash.as_deref() == Some(digest.as_str()) {
                    report.files_unchanged += 1;
                    continue;
                }

                let file_ent = self.upsert_entity(
                    project_id,
                    EntityKind::File,
                    &rel,
                    &name,
                    serde_json::json!({"size_bytes": bytes.len()}),
                    Some(&rel),
                    Some(&digest),
                    git_rev.as_deref(),
                    0.95,
                )?;
                let _ = self.upsert_relation(
                    project_id,
                    &proj_entity.id,
                    &file_ent.id,
                    "contains",
                    serde_json::json!({}),
                    1.0,
                );
                report.files_updated += 1;

                // Lightweight manifest dependency extraction.
                if name == "Cargo.toml" {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        if let Ok(val) = toml::from_str::<toml::Value>(text) {
                            for section in ["dependencies", "dev-dependencies"] {
                                if let Some(tbl) = val.get(section).and_then(|v| v.as_table()) {
                                    for (dep_name, dep_val) in tbl {
                                        let ver = dep_val
                                            .as_str()
                                            .map(|s| s.to_string())
                                            .or_else(|| {
                                                dep_val
                                                    .get("version")
                                                    .and_then(|v| v.as_str())
                                                    .map(|s| s.to_string())
                                            })
                                            .unwrap_or_else(|| "workspace/path".to_string());
                                        let dep_ent = self.upsert_entity(
                                            project_id,
                                            EntityKind::Dependency,
                                            &format!("cargo:{dep_name}"),
                                            dep_name,
                                            serde_json::json!({"ecosystem": "cargo", "version": ver, "section": section}),
                                            Some(&rel),
                                            None,
                                            git_rev.as_deref(),
                                            0.9,
                                        )?;
                                        let _ = self.upsert_relation(
                                            project_id,
                                            &file_ent.id,
                                            &dep_ent.id,
                                            "depends_on",
                                            serde_json::json!({"section": section}),
                                            0.95,
                                        );
                                        report.dependencies_found += 1;
                                    }
                                }
                            }
                        }
                    }
                } else if name == "package.json" {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                        for section in ["dependencies", "devDependencies"] {
                            if let Some(obj) = val.get(section).and_then(|v| v.as_object()) {
                                for (dep_name, ver_val) in obj {
                                    let ver = ver_val.as_str().unwrap_or("*").to_string();
                                    let dep_ent = self.upsert_entity(
                                        project_id,
                                        EntityKind::Dependency,
                                        &format!("npm:{dep_name}"),
                                        dep_name,
                                        serde_json::json!({"ecosystem": "npm", "version": ver, "section": section}),
                                        Some(&rel),
                                        None,
                                        git_rev.as_deref(),
                                        0.9,
                                    )?;
                                    let _ = self.upsert_relation(
                                        project_id,
                                        &file_ent.id,
                                        &dep_ent.id,
                                        "depends_on",
                                        serde_json::json!({"section": section}),
                                        0.95,
                                    );
                                    report.dependencies_found += 1;
                                }
                            }
                        }
                    }
                }

                // Lightweight deterministic symbol extraction for Rust and TS/JS files.
                if bytes.len() <= 262_144
                    && (name.ends_with(".rs")
                        || name.ends_with(".ts")
                        || name.ends_with(".tsx")
                        || name.ends_with(".js"))
                {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        let symbols = extract_public_symbols(&name, text, 40);
                        for (sym_kind, sym_name) in symbols {
                            let sym_ent = self.upsert_entity(
                                project_id,
                                EntityKind::Symbol,
                                &format!("sym:{rel}:{sym_name}"),
                                &sym_name,
                                serde_json::json!({"symbol_kind": sym_kind, "file": rel}),
                                Some(&rel),
                                None,
                                git_rev.as_deref(),
                                0.85,
                            )?;
                            let _ = self.upsert_relation(
                                project_id,
                                &file_ent.id,
                                &sym_ent.id,
                                "defines",
                                serde_json::json!({"kind": sym_kind}),
                                0.9,
                            );
                            report.symbols_found += 1;
                        }
                    }
                }
            }
        }

        if !hit_max_files {
            let now = Utc::now().to_rfc3339();
            self.storage.with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, canonical_key FROM world_entities WHERE project_id = ?1 AND kind = 'file' AND status = 'active'",
                )?;
                let rows = stmt.query_map(params![project_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                let stale_ids: Vec<String> = rows
                    .filter_map(|r| r.ok())
                    .filter(|(_, key)| !seen_file_keys.contains(key))
                    .map(|(id, _)| id)
                    .collect();
                for id in stale_ids {
                    conn.execute(
                        "UPDATE world_entities SET status = 'removed', updated_at = ?1 WHERE id = ?2",
                        params![now, id],
                    )?;
                }
                Ok(())
            })?;
        }

        let _ = self.extract_reward_criteria(project_id, root)?;
        Ok(report)
    }

    /// Deterministically predicts the likely outcome of an action using recorded world transitions,
    /// negative memories, active constraint entities, and approved/active skills (0 LLM tokens).
    pub fn predict_action(&self, project_id: &str, action: &str) -> Result<SwmPrediction> {
        let action_l = action.trim().to_lowercase();
        let symbol_tokens = extract_symbol_tokens(action);
        let matches_query = |haystack: &str| -> bool {
            let h = haystack.to_lowercase();
            (!action_l.is_empty() && h.contains(&action_l))
                || symbol_tokens.iter().any(|tok| h.contains(tok.as_str()))
        };

        self.storage.with_conn(|conn| {
            let mut success_count: i64 = 0;
            let mut failure_count: i64 = 0;
            let mut preconditions: Vec<String> = Vec::new();
            let mut seen_preconditions: HashSet<String> = HashSet::new();

            let mut trans_stmt = conn.prepare(
                "SELECT action, preconditions_json, success_count, failure_count
                 FROM world_transitions
                 WHERE project_id = ?1",
            )?;
            let trans_rows = trans_stmt.query_map(params![project_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            for row in trans_rows {
                let (t_action, pre_json, sc, fc) = row?;
                let t_action_l = t_action.to_lowercase();
                let matched = (!action_l.is_empty()
                    && (t_action_l == action_l || t_action_l.contains(&action_l)))
                    || symbol_tokens
                        .iter()
                        .any(|tok| t_action_l.contains(tok.as_str()));
                if matched {
                    success_count += sc;
                    failure_count += fc;
                    if let Ok(serde_json::Value::Array(arr)) =
                        serde_json::from_str::<serde_json::Value>(&pre_json)
                    {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                let trimmed = s.trim();
                                if !trimmed.is_empty()
                                    && seen_preconditions.insert(trimmed.to_string())
                                {
                                    preconditions.push(trimmed.to_string());
                                }
                            }
                        }
                    }
                }
            }

            let mut known_pitfalls: Vec<String> = Vec::new();
            let mut seen_pitfalls: HashSet<String> = HashSet::new();
            let mut exception_hints: Vec<String> = Vec::new();
            let mut seen_hints: HashSet<String> = HashSet::new();

            let mut mem_stmt = conn.prepare(
                "SELECT title, content, provenance_json
                 FROM memories
                 WHERE (project_id = ?1 OR project_id IS NULL)
                   AND status != 'archived'
                   AND memory_type = 'negative'
                 ORDER BY updated_at DESC
                 LIMIT 60",
            )?;
            let mem_rows = mem_stmt.query_map(params![project_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in mem_rows {
                let (title, content, prov_json) = row?;
                if matches_query(&title) || matches_query(&content) {
                    if known_pitfalls.len() < 5 {
                        let t = title.trim();
                        if !t.is_empty() && seen_pitfalls.insert(t.to_string()) {
                            known_pitfalls.push(t.to_string());
                        }
                    }
                    if exception_hints.len() < 5 {
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&prov_json) {
                            for key in ["reason", "error_category"] {
                                if exception_hints.len() >= 5 {
                                    break;
                                }
                                if let Some(hint) = val.get(key).and_then(|v| v.as_str()) {
                                    let h = hint.trim();
                                    if !h.is_empty() && seen_hints.insert(h.to_string()) {
                                        exception_hints.push(h.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut reward_stmt = conn.prepare(
                "SELECT name
                 FROM world_entities
                 WHERE project_id = ?1 AND kind = ?2 AND status = 'active'
                 ORDER BY updated_at DESC
                 LIMIT 5",
            )?;
            let reward_criteria: Vec<String> = reward_stmt
                .query_map(params![project_id, EntityKind::Constraint.as_str()], |r| {
                    r.get(0)
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;

            let mut matching_skills: Vec<String> = Vec::new();
            let mut seen_skills: HashSet<String> = HashSet::new();
            let mut skill_stmt = conn.prepare(
                "SELECT name, steps_json
                 FROM skills
                 WHERE (project_id = ?1 OR project_id IS NULL)
                   AND lifecycle_state IN ('approved', 'active')",
            )?;
            let skill_rows = skill_stmt.query_map(params![project_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in skill_rows {
                let (name, steps_json) = row?;
                if (matches_query(&name) || matches_query(&steps_json))
                    && matching_skills.len() < 3
                    && seen_skills.insert(name.clone())
                {
                    matching_skills.push(name);
                }
            }

            let total = success_count + failure_count;
            let pass_at_1 = if total > 0 {
                success_count as f64 / total as f64
            } else {
                0.0
            };
            let pass_pow_4 = pass_at_1.powi(4);

            let predicted_outcome = if (failure_count > 0 && success_count == 0)
                || (!known_pitfalls.is_empty() && success_count == 0)
            {
                "likely_failure"
            } else if success_count > 0 && failure_count == 0 {
                "likely_success"
            } else if success_count > 0 && failure_count > 0 {
                "mixed"
            } else {
                "unknown"
            };

            let confidence = if predicted_outcome == "unknown" {
                0.0
            } else {
                (0.5 + 0.08 * (total + known_pitfalls.len() as i64) as f64).min(0.95)
            };

            Ok(SwmPrediction {
                action: action.to_string(),
                predicted_outcome: predicted_outcome.to_string(),
                confidence,
                success_count,
                failure_count,
                pass_pow_4,
                preconditions,
                known_pitfalls,
                exception_hints,
                reward_criteria,
                matching_skills,
            })
        })
    }

    /// Deterministically extracts verification/acceptance command gates from `AGENTS.md` and
    /// `.github/workflows/*.{yml,yaml}` and upserts them as `EntityKind::Constraint` entities.
    pub fn extract_reward_criteria(
        &self,
        project_id: &str,
        workspace_root: &Path,
    ) -> Result<usize> {
        const MAX_GATES: usize = 20;
        const GATE_PATTERNS: &[&str] = &[
            "cargo fmt",
            "cargo clippy",
            "cargo test",
            "cargo build",
            "npm test",
            "pytest",
            "go test",
        ];

        let mut sources: Vec<(std::path::PathBuf, String)> = Vec::new();
        let agents_md = workspace_root.join("AGENTS.md");
        if agents_md.is_file() {
            sources.push((agents_md, "AGENTS.md".to_string()));
        }

        let workflows_dir = workspace_root.join(".github").join("workflows");
        if workflows_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&workflows_dir) {
                let mut wf_files: Vec<(std::path::PathBuf, String)> = Vec::new();
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase());
                    if matches!(ext.as_deref(), Some("yml") | Some("yaml")) {
                        let fname = entry.file_name().to_string_lossy().to_string();
                        wf_files.push((path, format!(".github/workflows/{fname}")));
                    }
                }
                wf_files.sort_by(|a, b| a.1.cmp(&b.1));
                sources.extend(wf_files);
            }
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut upserted = 0usize;

        for (path, rel_path) in sources {
            if upserted >= MAX_GATES {
                break;
            }
            let Ok(safe_path) = guard_path_within(workspace_root, &path) else {
                continue;
            };
            let Ok(bytes) = fs::read(&safe_path) else {
                continue;
            };
            if bytes.len() > 512_000 {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };

            for raw_line in text.lines() {
                if upserted >= MAX_GATES {
                    break;
                }
                let trimmed = raw_line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                    continue;
                }
                let Some(clean_cmd) = normalize_reward_gate_line(trimmed, GATE_PATTERNS) else {
                    continue;
                };
                if !seen.insert(clean_cmd.clone()) {
                    continue;
                }
                let gate_slug = slugify_gate(&clean_cmd, 64);
                if gate_slug.is_empty() {
                    continue;
                }
                let canonical_key = format!("reward:{gate_slug}");
                self.upsert_entity(
                    project_id,
                    EntityKind::Constraint,
                    &canonical_key,
                    &clean_cmd,
                    serde_json::json!({
                        "dimension": "reward",
                        "command": clean_cmd,
                        "source": rel_path,
                        "reason": "Project verification / review gate",
                    }),
                    Some(&rel_path),
                    None,
                    None,
                    0.85,
                )?;
                upserted += 1;
            }
        }

        Ok(upserted)
    }
}

fn extract_symbol_tokens(action: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in action.split_whitespace() {
        if out.len() >= 6 {
            break;
        }
        let cleaned = raw
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
            .trim_end_matches([',', '.', ';', '?', '!'])
            .to_lowercase();
        if cleaned.is_empty() {
            continue;
        }
        if cleaned
            .chars()
            .any(|c| c.is_ascii_punctuation() && c != '_')
            && seen.insert(cleaned.clone())
        {
            out.push(cleaned);
        }
    }
    out
}

fn normalize_reward_gate_line(line: &str, patterns: &[&str]) -> Option<String> {
    let mut s = line.trim();
    // Strip markdown list bullets or YAML list dash.
    while let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
        s = rest.trim();
    }
    // Strip YAML `run:` prefix (case-insensitive, UTF-8 char-boundary safe).
    if s.is_char_boundary(4) && s[..4].eq_ignore_ascii_case("run:") {
        s = s[4..].trim();
    }
    // Strip outer backticks / quotes.
    s = s.trim_matches(|c: char| matches!(c, '`' | '"' | '\''));
    // Normalize internal whitespace.
    let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() || normalized.starts_with('#') || normalized.starts_with("//") {
        return None;
    }
    let lower = normalized.to_lowercase();
    if patterns.iter().any(|p| lower.contains(p)) {
        Some(normalized)
    } else {
        None
    }
}

fn slugify_gate(cmd: &str, max_len: usize) -> String {
    let mut slug = String::with_capacity(cmd.len().min(max_len));
    let mut prev_dash = false;
    for ch in cmd.chars() {
        if slug.len() >= max_len {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

fn extract_public_symbols(filename: &str, text: &str, cap: usize) -> Vec<(&'static str, String)> {
    static RS_RE: OnceLock<Regex> = OnceLock::new();
    static TS_RE: OnceLock<Regex> = OnceLock::new();

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if filename.ends_with(".rs") {
        let re = RS_RE.get_or_init(|| {
            Regex::new(r"(?m)^\s*pub(?:\([^)]*\))?\s+(?:async\s+)?(fn|struct|enum|trait|mod)\s+([A-Za-z_][A-Za-z0-9_]*)")
                .expect("valid rust symbol regex")
        });
        for caps in re.captures_iter(text) {
            if out.len() >= cap {
                break;
            }
            let kind = match &caps[1] {
                "fn" => "fn",
                "struct" => "struct",
                "enum" => "enum",
                "trait" => "trait",
                _ => "mod",
            };
            let name = caps[2].to_string();
            if seen.insert(name.clone()) {
                out.push((kind, name));
            }
        }
    } else {
        let re = TS_RE.get_or_init(|| {
            Regex::new(r"(?m)^\s*export\s+(?:default\s+)?(?:async\s+)?(function|class|interface|type)\s+([A-Za-z_][A-Za-z0-9_]*)")
                .expect("valid ts symbol regex")
        });
        for caps in re.captures_iter(text) {
            if out.len() >= cap {
                break;
            }
            let kind = match &caps[1] {
                "function" => "function",
                "class" => "class",
                "interface" => "interface",
                _ => "type",
            };
            let name = caps[2].to_string();
            if seen.insert(name.clone()) {
                out.push((kind, name));
            }
        }
    }
    out
}

pub fn read_git_head(root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if out.status.success() {
        let rev = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !rev.is_empty() {
            return Some(rev);
        }
    }
    None
}
