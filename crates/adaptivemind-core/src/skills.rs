use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AdaptiveMindError, Result};
use crate::security::{redact_secrets, validate_safe_command_arg, validate_skill_permissions};
use crate::storage::Storage;
use crate::types::{parse_dt, SkillExceptionHandler, SkillRecord, SkillState};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewSkill {
    pub project_id: Option<String>,
    pub name: String,
    pub scope: String,
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub preconditions: Vec<String>,
    #[serde(default)]
    pub required_permissions: Vec<String>,
    pub steps: Vec<String>,
    #[serde(default)]
    pub expected_result: String,
    #[serde(default)]
    pub verification: serde_json::Value,
    #[serde(default)]
    pub limitations: Vec<String>,
    #[serde(default)]
    pub source_experience_ids: Vec<String>,
    #[serde(default)]
    pub invalidation_rules: Vec<String>,
    #[serde(default)]
    pub exception_handlers: Vec<SkillExceptionHandler>,
    #[serde(default)]
    pub postconditions: Vec<String>,
}

#[derive(Clone)]
pub struct SkillEngine {
    storage: Storage,
}

impl SkillEngine {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    fn row_to_skill(r: &Row<'_>) -> rusqlite::Result<SkillRecord> {
        let parse_vec = |idx: usize| -> Vec<String> {
            r.get::<_, String>(idx)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        };
        Ok(SkillRecord {
            id: r.get(0)?,
            project_id: r.get(1)?,
            name: r.get(2)?,
            version: r.get(3)?,
            scope: r.get(4)?,
            description: r.get(5)?,
            inputs: parse_vec(6),
            preconditions: parse_vec(7),
            required_permissions: parse_vec(8),
            steps: parse_vec(9),
            expected_result: r.get(10)?,
            verification: serde_json::from_str(&r.get::<_, String>(11)?)
                .unwrap_or(serde_json::json!({})),
            limitations: parse_vec(12),
            lifecycle_state: r
                .get::<_, String>(13)?
                .parse()
                .unwrap_or(SkillState::Candidate),
            source_experience_ids: parse_vec(14),
            invalidation_rules: parse_vec(15),
            exception_handlers: r
                .get::<_, String>(16)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            postconditions: parse_vec(17),
            success_count: r.get(18)?,
            failure_count: r.get(19)?,
            created_at: parse_dt(&r.get::<_, String>(20)?),
            updated_at: parse_dt(&r.get::<_, String>(21)?),
        })
    }

    /// Proposes a new declarative skill in `candidate` state after enforcing permission checks.
    pub fn propose(&self, input: NewSkill, allow_shell: bool) -> Result<SkillRecord> {
        validate_skill_permissions(&input.required_permissions, allow_shell)?;
        for step in &input.steps {
            if step.trim().is_empty() {
                continue;
            }
            // Declarative steps are stored as instructions; still block obvious shell injection chains in input specs.
        }
        for inp in &input.inputs {
            validate_safe_command_arg(inp)?;
        }

        let name = redact_secrets(input.name.trim());
        if name.is_empty() {
            return Err(AdaptiveMindError::InvalidInput(
                "skill name cannot be empty".into(),
            ));
        }
        let scope = if input.scope == "global" {
            "global"
        } else {
            "project"
        };
        let description = redact_secrets(&input.description);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let now_str = now.to_rfc3339();

        self.storage.with_conn(|conn| {
            conn.execute(
                "INSERT INTO skills
                 (id, project_id, name, version, scope, description, inputs_json, preconditions_json,
                  required_permissions_json, steps_json, expected_result, verification_json, limitations_json,
                  lifecycle_state, source_experience_ids_json, invalidation_rules_json,
                  exception_handlers_json, postconditions_json,
                  success_count, failure_count, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'candidate', ?13, ?14, ?15, ?16, 0, 0, ?17, ?18)",
                params![
                    &id,
                    input.project_id.as_deref(),
                    &name,
                    scope,
                    &description,
                    serde_json::to_string(&input.inputs)?,
                    serde_json::to_string(&input.preconditions)?,
                    serde_json::to_string(&input.required_permissions)?,
                    serde_json::to_string(&input.steps)?,
                    redact_secrets(&input.expected_result),
                    serde_json::to_string(&input.verification)?,
                    serde_json::to_string(&input.limitations)?,
                    serde_json::to_string(&input.source_experience_ids)?,
                    serde_json::to_string(&input.invalidation_rules)?,
                    serde_json::to_string(&input.exception_handlers)?,
                    serde_json::to_string(&input.postconditions)?,
                    &now_str,
                    &now_str
                ],
            )?;
            Ok(())
        })?;

        self.storage.log_audit(
            input.project_id.as_deref(),
            "skill_engine",
            "propose",
            "skills",
            &id,
            None,
            Some(&serde_json::json!({"name": name, "state": "candidate"})),
        )?;

        self.get(&id)
    }

    pub fn get(&self, id: &str) -> Result<SkillRecord> {
        self.storage.with_conn(|conn| {
            conn.query_row(
                "SELECT id, project_id, name, version, scope, description, inputs_json, preconditions_json,
                        required_permissions_json, steps_json, expected_result, verification_json, limitations_json,
                        lifecycle_state, source_experience_ids_json, invalidation_rules_json,
                        exception_handlers_json, postconditions_json,
                        success_count, failure_count, created_at, updated_at
                 FROM skills WHERE id = ?1",
                params![id],
                Self::row_to_skill,
            )
            .optional()?
            .ok_or_else(|| AdaptiveMindError::NotFound(format!("skill {id}")))
        })
    }

    pub fn list(
        &self,
        project_id: Option<&str>,
        include_global: bool,
        state: Option<SkillState>,
        query: Option<&str>,
    ) -> Result<Vec<SkillRecord>> {
        self.storage.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, project_id, name, version, scope, description, inputs_json, preconditions_json,
                        required_permissions_json, steps_json, expected_result, verification_json, limitations_json,
                        lifecycle_state, source_experience_ids_json, invalidation_rules_json,
                        exception_handlers_json, postconditions_json,
                        success_count, failure_count, created_at, updated_at
                 FROM skills WHERE 1=1",
            );
            let mut bind: Vec<rusqlite::types::Value> = Vec::new();
            match (project_id, include_global) {
                (Some(pid), true) => {
                    sql.push_str(" AND (project_id = ? OR project_id IS NULL OR scope = 'global')");
                    bind.push(pid.to_string().into());
                }
                (Some(pid), false) => {
                    sql.push_str(" AND project_id = ?");
                    bind.push(pid.to_string().into());
                }
                (None, _) => {}
            }
            if let Some(st) = state {
                sql.push_str(" AND lifecycle_state = ?");
                bind.push(st.as_str().to_string().into());
            }
            if let Some(q) = query {
                if !q.trim().is_empty() {
                    sql.push_str(" AND (name LIKE ? OR description LIKE ? OR steps_json LIKE ?)");
                    let pat = format!("%{}%", q.trim());
                    bind.push(pat.clone().into());
                    bind.push(pat.clone().into());
                    bind.push(pat.into());
                }
            }
            sql.push_str(" ORDER BY updated_at DESC LIMIT 100");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind), Self::row_to_skill)?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        })
    }

    pub fn transition(&self, id: &str, target: SkillState) -> Result<SkillRecord> {
        let cur = self.get(id)?;
        if !cur.lifecycle_state.can_transition_to(target) {
            return Err(AdaptiveMindError::InvalidTransition {
                from: cur.lifecycle_state.as_str().to_string(),
                to: target.as_str().to_string(),
            });
        }
        let now_str = Utc::now().to_rfc3339();
        self.storage.with_conn(|conn| {
            conn.execute(
                "UPDATE skills SET lifecycle_state = ?1, version = version + 1, updated_at = ?2 WHERE id = ?3",
                params![target.as_str(), &now_str, id],
            )?;
            Ok(())
        })?;
        self.storage.log_audit(
            cur.project_id.as_deref(),
            "skill_engine",
            "transition",
            "skills",
            id,
            Some(&serde_json::json!({"state": cur.lifecycle_state.as_str()})),
            Some(&serde_json::json!({"state": target.as_str()})),
        )?;
        self.get(id)
    }

    /// Validates a skill's schema, permissions, and declarative step safety.
    pub fn validate(
        &self,
        id: &str,
        allow_shell: bool,
    ) -> Result<(SkillRecord, bool, Vec<String>)> {
        let skill = self.get(id)?;
        let mut issues = Vec::new();
        if skill.steps.is_empty() {
            issues.push("skill has no executable or declarative steps".to_string());
        }
        if skill.description.trim().is_empty() {
            issues.push("skill description is empty".to_string());
        }
        if let Err(e) = validate_skill_permissions(&skill.required_permissions, allow_shell) {
            issues.push(e.to_string());
        }
        let ok = issues.is_empty();
        if ok && skill.lifecycle_state == SkillState::Candidate {
            let updated = self.transition(id, SkillState::Validation)?;
            return Ok((updated, true, issues));
        }
        Ok((skill, ok, issues))
    }

    /// Validates, approves, and activates a skill in one policy-checked flow.
    /// Idempotent if already `Active`; returns `InvalidInput` if `Archived` or validation fails.
    pub fn approve_and_activate(&self, id: &str, allow_shell: bool) -> Result<SkillRecord> {
        let (skill, valid, issues) = self.validate(id, allow_shell)?;
        if !valid {
            return Err(AdaptiveMindError::InvalidInput(format!(
                "skill validation failed: {}",
                issues.join("; ")
            )));
        }
        match skill.lifecycle_state {
            SkillState::Active => Ok(skill),
            SkillState::Archived => Err(AdaptiveMindError::InvalidInput(format!(
                "cannot activate archived skill '{}'",
                skill.name
            ))),
            SkillState::Deprecated | SkillState::Candidate => {
                self.transition(id, SkillState::Validation)?;
                self.transition(id, SkillState::Approved)?;
                self.transition(id, SkillState::Active)
            }
            SkillState::Validation => {
                self.transition(id, SkillState::Approved)?;
                self.transition(id, SkillState::Active)
            }
            SkillState::Approved => self.transition(id, SkillState::Active),
        }
    }

    /// Returns a declarative execution plan (never executes arbitrary shell code automatically)
    /// after verifying permissions and lifecycle state.
    pub fn prepare_execution(&self, id: &str, allow_shell: bool) -> Result<serde_json::Value> {
        let skill = self.get(id)?;
        validate_skill_permissions(&skill.required_permissions, allow_shell)?;
        if !matches!(
            skill.lifecycle_state,
            SkillState::Approved | SkillState::Active
        ) {
            return Err(AdaptiveMindError::PermissionDenied(format!(
                "skill '{}' is in state '{}' and cannot execute until approved/active",
                skill.name,
                skill.lifecycle_state.as_str()
            )));
        }
        Ok(serde_json::json!({
            "mode": "declarative_plan",
            "skill_id": skill.id,
            "name": skill.name,
            "version": skill.version,
            "preconditions": skill.preconditions,
            "required_permissions": skill.required_permissions,
            "steps": skill.steps,
            "expected_result": skill.expected_result,
            "verification": skill.verification,
            "exception_handlers": skill.exception_handlers,
            "postconditions": skill.postconditions,
            "pass_at_1": skill.pass_at_1(),
            "pass_pow_4": skill.pass_pow_k(4),
        }))
    }

    pub fn record_run_outcome(&self, id: &str, success: bool) -> Result<SkillRecord> {
        let now_str = Utc::now().to_rfc3339();
        self.storage.with_conn(|conn| {
            if success {
                conn.execute(
                    "UPDATE skills SET success_count = success_count + 1, updated_at = ?1 WHERE id = ?2",
                    params![&now_str, id],
                )?;
            } else {
                conn.execute(
                    "UPDATE skills SET failure_count = failure_count + 1, updated_at = ?1 WHERE id = ?2",
                    params![&now_str, id],
                )?;
            }
            Ok(())
        })?;
        self.get(id)
    }
}
