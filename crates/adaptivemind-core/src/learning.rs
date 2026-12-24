use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::error::Result;
use crate::memory::{MemoryEngine, NewMemory};
use crate::observation::ObservationEngine;
use crate::skills::{NewSkill, SkillEngine};
use crate::storage::Storage;
use crate::types::{
    EntityKind, KnowledgeStatus, MemoryType, ObservationOutcome, SkillExceptionHandler,
};
use crate::world_model::WorldModelEngine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningReport {
    pub observations_processed: usize,
    pub memories_created: usize,
    pub memories_reinforced: usize,
    pub negative_memories_created: usize,
    pub world_transitions_updated: usize,
    pub skill_candidates_proposed: usize,
    pub workflow_candidates_proposed: usize,
    pub contradictions_detected: usize,
    pub learning_tokens_used: i64,
    pub elapsed_ms: u64,
}

#[derive(Clone)]
pub struct LearningEngine {
    storage: Storage,
    observations: ObservationEngine,
    memory: MemoryEngine,
    world: WorldModelEngine,
    skills: SkillEngine,
}

/// Deterministic error classifier for failing observations (zero LLM cost).
pub fn classify_error(text: &str, exit_code: Option<i32>) -> &'static str {
    let l = text.to_ascii_lowercase();
    if l.contains("error[e")
        || l.contains("cannot find")
        || l.contains("mismatched types")
        || l.contains("syntaxerror")
        || l.contains("could not compile")
    {
        "compile_error"
    } else if l.contains("test failed")
        || l.contains("assertion")
        || l.contains("failed;")
        || l.contains("panic")
    {
        "test_failure"
    } else if l.contains("not found")
        || l.contains("is not recognized")
        || l.contains("command not found")
        || exit_code == Some(127)
    {
        "missing_binary"
    } else if l.contains("permission denied")
        || l.contains("unauthorizedaccess")
        || l.contains("access is denied")
    {
        "permission_denied"
    } else if l.contains("not a valid statement separator")
        || l.contains("unexpected token")
        || l.contains("bad flag")
        || l.contains("unexpected argument")
    {
        "shell_syntax"
    } else {
        "runtime_error"
    }
}

impl LearningEngine {
    pub fn new(storage: Storage) -> Self {
        Self {
            observations: ObservationEngine::new(storage.clone()),
            memory: MemoryEngine::new(storage.clone()),
            world: WorldModelEngine::new(storage.clone()),
            skills: SkillEngine::new(storage.clone()),
            storage,
        }
    }

    /// Runs the deterministic Continual Learning pipeline over observations for a project
    /// (or a single session). Requires zero LLM calls and produces auditable, evidence-backed updates.
    pub fn run_deterministic(
        &self,
        project_id: &str,
        session_id: Option<&str>,
        min_skill_occurrences: usize,
        allow_shell: bool,
    ) -> Result<LearningReport> {
        let start = Instant::now();
        let obs_list = if let Some(sid) = session_id {
            self.observations.list_for_session(sid)?
        } else {
            self.observations.list_recent_for_project(project_id, 500)?
        };

        let mut report = LearningReport {
            observations_processed: obs_list.len(),
            memories_created: 0,
            memories_reinforced: 0,
            negative_memories_created: 0,
            world_transitions_updated: 0,
            skill_candidates_proposed: 0,
            workflow_candidates_proposed: 0,
            contradictions_detected: 0,
            learning_tokens_used: 0,
            elapsed_ms: 0,
        };

        // Track repeated successful commands and multi-step sequences (per session) for skill mining.
        let mut success_cmd_counts: HashMap<String, Vec<String>> = HashMap::new();
        let mut outcome_by_cmd: HashMap<String, (usize, usize)> = HashMap::new();
        let mut success_seq_by_session: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut observed_error_categories: HashSet<&'static str> = HashSet::new();

        for obs in &obs_list {
            let cmd = obs.command.as_deref().unwrap_or("").trim();
            let tool = obs.tool_name.as_deref().unwrap_or(&obs.kind);

            if !cmd.is_empty() {
                let entry = outcome_by_cmd.entry(cmd.to_string()).or_insert((0, 0));
                match obs.outcome {
                    ObservationOutcome::Success => entry.0 += 1,
                    ObservationOutcome::Failure | ObservationOutcome::Error => entry.1 += 1,
                    ObservationOutcome::Neutral => {}
                }

                // Update World Model command entity & transition.
                let ent = self.world.upsert_entity(
                    project_id,
                    EntityKind::Command,
                    &format!("cmd:{cmd}"),
                    cmd,
                    serde_json::json!({"tool": tool, "last_exit_code": obs.exit_code}),
                    None,
                    None,
                    None,
                    0.8,
                )?;
                let succeeded =
                    obs.outcome == ObservationOutcome::Success || obs.exit_code == Some(0);
                let _ = self.world.record_transition(
                    project_id,
                    &ent.id,
                    cmd,
                    serde_json::json!(["workspace_ready"]),
                    serde_json::json!({"exit_code": 0}),
                    serde_json::json!({"exit_code": obs.exit_code, "outcome": obs.outcome.as_str()}),
                    succeeded,
                )?;
                report.world_transitions_updated += 1;

                if succeeded {
                    success_cmd_counts
                        .entry(cmd.to_string())
                        .or_default()
                        .push(obs.id.clone());
                    success_seq_by_session
                        .entry(obs.session_id.clone())
                        .or_default()
                        .push((cmd.to_string(), obs.id.clone()));
                } else if matches!(
                    obs.outcome,
                    ObservationOutcome::Failure | ObservationOutcome::Error
                ) || obs.exit_code.is_some_and(|c| c != 0)
                {
                    let detail = obs
                        .payload_json
                        .get("error")
                        .and_then(|v| v.as_str())
                        .or_else(|| obs.payload_json.get("stderr").and_then(|v| v.as_str()))
                        .unwrap_or("non-zero exit or failure outcome");
                    let category = classify_error(detail, obs.exit_code);
                    observed_error_categories.insert(category);
                    let (_rec, created) = self.memory.record(
                        NewMemory {
                            project_id: Some(project_id.to_string()),
                            memory_type: MemoryType::Negative,
                            title: format!("Avoid failing command [{category}]: {cmd}"),
                            content: format!(
                                "Command `{cmd}` failed (category={category}, tool={tool}, exit_code={:?}). Observed issue: {detail}",
                                obs.exit_code
                            ),
                            provenance_json: serde_json::json!({
                                "source": "learning_engine_deterministic",
                                "error_category": category,
                                "dimension": "reason",
                                "reason": format!("Observed {} failure for `{}`", category, cmd),
                                "observation_id": obs.id,
                                "session_id": obs.session_id,
                            }),
                            confidence: 0.72,
                            status: KnowledgeStatus::Verified,
                            expires_at: None,
                        },
                        None,
                    )?;
                    if created {
                        report.memories_created += 1;
                        report.negative_memories_created += 1;
                    } else {
                        report.memories_reinforced += 1;
                    }
                }
            }
        }

        let threshold = min_skill_occurrences.max(2);
        let existing_skills = self.skills.list(Some(project_id), false, None, None)?;
        let mut existing_names: HashSet<String> = existing_skills
            .into_iter()
            .map(|s| s.name.to_ascii_lowercase())
            .collect();

        let mut exception_handlers = Vec::new();
        if observed_error_categories.contains("shell_syntax") {
            exception_handlers.push(SkillExceptionHandler {
                error_pattern: "&&".into(),
                recovery_action: "Replace '&&' with ';' and check $LASTEXITCODE in Windows PowerShell 5.1".into(),
                reason: "shell_syntax failure prevention".into(),
            });
        }
        if observed_error_categories.contains("missing_binary") {
            exception_handlers.push(SkillExceptionHandler {
                error_pattern: "not recognized".into(),
                recovery_action: "Verify the binary is installed and available on PATH (check 'command not found' or tool location)".into(),
                reason: "missing_binary failure prevention".into(),
            });
        }

        // Single-command contradictions, verified procedures, and skill candidates.
        for (cmd, (succ, fail)) in &outcome_by_cmd {
            if *succ > 0 && *fail > 0 {
                report.contradictions_detected += 1;
                let (_m, created) = self.memory.record(
                    NewMemory {
                        project_id: Some(project_id.to_string()),
                        memory_type: MemoryType::Semantic,
                        title: format!("Conditional behavior: {cmd}"),
                        content: format!(
                            "Command `{cmd}` has mixed outcomes ({succ} successes, {fail} failures). Verify preconditions before retrying."
                        ),
                        provenance_json: serde_json::json!({"source": "contradiction_detector"}),
                        confidence: 0.6,
                        status: KnowledgeStatus::Hypothesis,
                        expires_at: None,
                    },
                    None,
                )?;
                if created {
                    report.memories_created += 1;
                } else {
                    report.memories_reinforced += 1;
                }
            } else if *succ >= threshold {
                let (_m, created) = self.memory.record(
                    NewMemory {
                        project_id: Some(project_id.to_string()),
                        memory_type: MemoryType::Procedural,
                        title: format!("Verified command: {cmd}"),
                        content: format!(
                            "Command `{cmd}` succeeded {succ} times with zero recorded failures."
                        ),
                        provenance_json: serde_json::json!({
                            "source": "learning_engine_deterministic",
                            "success_count": succ
                        }),
                        confidence: (0.65 + (*succ as f64 * 0.05)).min(0.95),
                        status: KnowledgeStatus::Verified,
                        expires_at: None,
                    },
                    None,
                )?;
                if created {
                    report.memories_created += 1;
                } else {
                    report.memories_reinforced += 1;
                }

                let skill_name = format!("run-{}", slug_cmd(cmd));
                if existing_names.insert(skill_name.clone()) {
                    let source_ids = success_cmd_counts.get(cmd).cloned().unwrap_or_default();
                    let _ = self.skills.propose(
                        NewSkill {
                            project_id: Some(project_id.to_string()),
                            name: skill_name,
                            scope: "project".to_string(),
                            description: format!(
                                "Auto-discovered declarative workflow for `{cmd}` ({succ} verified successes)."
                            ),
                            inputs: vec![],
                            preconditions: vec!["Verify working directory and project preconditions".to_string()],
                            required_permissions: vec!["read:workspace".to_string()],
                            steps: vec![
                                "Check preconditions in world model".to_string(),
                                format!("Run command via host agent: {cmd}"),
                                "Verify exit code is 0 and inspect output".to_string(),
                            ],
                            expected_result: format!("`{cmd}` completes with exit code 0"),
                            verification: serde_json::json!({"expected_exit_code": 0}),
                            limitations: vec!["Requires human/policy approval before activation".to_string()],
                            source_experience_ids: source_ids,
                            invalidation_rules: vec!["Invalidate if command fails twice consecutively".to_string()],
                            exception_handlers: exception_handlers.clone(),
                            postconditions: vec!["exit_code == 0".into()],
                        },
                        allow_shell,
                    );
                    report.skill_candidates_proposed += 1;
                }
            }
        }

        // Multi-step sequence mining: consecutive successful command pairs (A -> B).
        let mut pair_counts: HashMap<(String, String), (usize, Vec<String>)> = HashMap::new();
        for seq in success_seq_by_session.values() {
            for win in seq.windows(2) {
                let (a, id_a) = &win[0];
                let (b, id_b) = &win[1];
                if a == b {
                    continue;
                }
                let entry = pair_counts
                    .entry((a.clone(), b.clone()))
                    .or_insert_with(|| (0, Vec::new()));
                entry.0 += 1;
                entry.1.push(id_a.clone());
                entry.1.push(id_b.clone());
            }
        }

        for ((a, b), (count, src_ids)) in pair_counts {
            if count < threshold {
                continue;
            }
            let wf_name = format!("workflow-{}-then-{}", slug_cmd(&a), slug_cmd(&b));
            if existing_names.insert(wf_name.clone()) {
                let mut dedup_ids = src_ids;
                dedup_ids.sort();
                dedup_ids.dedup();
                let _ = self.skills.propose(
                    NewSkill {
                        project_id: Some(project_id.to_string()),
                        name: wf_name,
                        scope: "project".to_string(),
                        description: format!(
                            "Auto-discovered 2-step workflow observed {count} times: `{a}` → `{b}`."
                        ),
                        inputs: vec![],
                        preconditions: vec![
                            "Verify working directory and project preconditions".to_string()
                        ],
                        required_permissions: vec!["read:workspace".to_string()],
                        steps: vec![
                            format!("Step 1: Run `{a}` and confirm exit code 0"),
                            format!("Step 2: Run `{b}` and confirm exit code 0"),
                        ],
                        expected_result: format!("Both `{a}` and `{b}` complete with exit code 0"),
                        verification: serde_json::json!({"expected_exit_code": 0, "steps": 2}),
                        limitations: vec![
                            "Requires human/policy approval before activation".to_string()
                        ],
                        source_experience_ids: dedup_ids,
                        invalidation_rules: vec![
                            "Invalidate if either step fails twice consecutively".to_string(),
                        ],
                        exception_handlers: exception_handlers.clone(),
                        postconditions: vec!["exit_code == 0".into()],
                    },
                    allow_shell,
                );
                report.workflow_candidates_proposed += 1;
                report.skill_candidates_proposed += 1;
            }
        }

        report.elapsed_ms = start.elapsed().as_millis() as u64;
        let _ = self.storage.log_audit(
            Some(project_id),
            "learning_engine",
            "run_deterministic",
            "memories",
            session_id.unwrap_or(project_id),
            None,
            Some(&serde_json::to_value(&report).unwrap_or_default()),
        );
        Ok(report)
    }
}

fn slug_cmd(cmd: &str) -> String {
    cmd.split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}
