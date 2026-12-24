use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::error::Result;
use crate::memory::MemoryEngine;
use crate::security::guard_path_within;
use crate::storage::Storage;
use crate::types::{hash_bytes, EntityKind, KnowledgeStatus};
use crate::world_model::{read_git_head, WorldModelEngine};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub checked_entities: usize,
    pub valid_entities: usize,
    pub stale_entities: usize,
    pub missing_files: Vec<String>,
    pub hash_mismatches: Vec<String>,
    pub git_rev_drifts: usize,
    pub expired_memories_marked_stale: usize,
}

#[derive(Clone)]
pub struct ValidationEngine {
    storage: Storage,
    world: WorldModelEngine,
    memory: MemoryEngine,
}

impl ValidationEngine {
    pub fn new(storage: Storage) -> Self {
        Self {
            world: WorldModelEngine::new(storage.clone()),
            memory: MemoryEngine::new(storage.clone()),
            storage,
        }
    }

    /// Verifies file entities (existence + BLAKE3 hash), git HEAD drift, and expired memories.
    pub fn verify_project(&self, project_id: &str, root: &Path) -> Result<ValidationReport> {
        let current_git_rev = read_git_head(root);
        let entities =
            self.world
                .query_entities(project_id, Some(EntityKind::File), None, 5_000)?;

        let mut report = ValidationReport {
            checked_entities: 0,
            valid_entities: 0,
            stale_entities: 0,
            missing_files: Vec::new(),
            hash_mismatches: Vec::new(),
            git_rev_drifts: 0,
            expired_memories_marked_stale: 0,
        };

        for ent in entities {
            report.checked_entities += 1;
            let Some(rel) = ent.file_path.as_deref() else {
                continue;
            };
            let full_path = match guard_path_within(root, Path::new(rel)) {
                Ok(p) => p,
                Err(_) => {
                    self.world.mark_entity_stale(&ent.id)?;
                    report.stale_entities += 1;
                    report.missing_files.push(rel.to_string());
                    continue;
                }
            };

            if !full_path.exists() {
                self.world.mark_entity_stale(&ent.id)?;
                report.stale_entities += 1;
                report.missing_files.push(rel.to_string());
                continue;
            }

            if let Some(expected_hash) = ent.content_hash.as_deref() {
                if let Ok(bytes) = fs::read(&full_path) {
                    let actual_hash = hash_bytes(&bytes);
                    if actual_hash != expected_hash {
                        self.world.mark_entity_stale(&ent.id)?;
                        report.stale_entities += 1;
                        report.hash_mismatches.push(rel.to_string());
                        continue;
                    }
                }
            }

            if let (Some(stored_rev), Some(curr_rev)) =
                (ent.git_rev.as_deref(), current_git_rev.as_deref())
            {
                if stored_rev != curr_rev {
                    report.git_rev_drifts += 1;
                }
            }

            report.valid_entities += 1;
        }

        // Check expired working/temporary memories.
        let now = chrono::Utc::now();
        let mems = self
            .memory
            .list_scoped(Some(project_id), false, None, 1000)?;
        for m in mems {
            if let Some(exp) = m.expires_at {
                if exp < now
                    && m.status != KnowledgeStatus::Stale
                    && m.status != KnowledgeStatus::Archived
                {
                    let _ = self.memory.invalidate(&m.id, "expired_at passed");
                    report.expired_memories_marked_stale += 1;
                }
            }
        }

        let _ = self.storage.log_audit(
            Some(project_id),
            "validation_engine",
            "verify_project",
            "world_entities",
            project_id,
            None,
            Some(&serde_json::to_value(&report).unwrap_or_default()),
        );

        Ok(report)
    }
}
