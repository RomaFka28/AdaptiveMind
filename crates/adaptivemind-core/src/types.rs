use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

use crate::error::AdaptiveMindError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryType {
    Episodic,
    Semantic,
    Procedural,
    Working,
    Negative,
    Environmental,
}

impl MemoryType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Episodic => "episodic",
            Self::Semantic => "semantic",
            Self::Procedural => "procedural",
            Self::Working => "working",
            Self::Negative => "negative",
            Self::Environmental => "environmental",
        }
    }

    pub fn all() -> &'static [MemoryType] {
        &[
            Self::Episodic,
            Self::Semantic,
            Self::Procedural,
            Self::Working,
            Self::Negative,
            Self::Environmental,
        ]
    }
}

impl fmt::Display for MemoryType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MemoryType {
    type Err = AdaptiveMindError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "episodic" => Ok(Self::Episodic),
            "semantic" => Ok(Self::Semantic),
            "procedural" => Ok(Self::Procedural),
            "working" => Ok(Self::Working),
            "negative" => Ok(Self::Negative),
            "environmental" => Ok(Self::Environmental),
            other => Err(AdaptiveMindError::InvalidInput(format!(
                "unknown memory type: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeStatus {
    Observation,
    Hypothesis,
    Verified,
    Refuted,
    Stale,
    Archived,
}

impl KnowledgeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Observation => "observation",
            Self::Hypothesis => "hypothesis",
            Self::Verified => "verified",
            Self::Refuted => "refuted",
            Self::Stale => "stale",
            Self::Archived => "archived",
        }
    }

    pub fn weight(&self) -> f64 {
        match self {
            Self::Verified => 1.0,
            Self::Hypothesis => 0.65,
            Self::Observation => 0.55,
            Self::Stale => 0.25,
            Self::Refuted => 0.1,
            Self::Archived => 0.05,
        }
    }
}

impl fmt::Display for KnowledgeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for KnowledgeStatus {
    type Err = AdaptiveMindError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "observation" => Ok(Self::Observation),
            "hypothesis" => Ok(Self::Hypothesis),
            "verified" => Ok(Self::Verified),
            "refuted" => Ok(Self::Refuted),
            "stale" => Ok(Self::Stale),
            "archived" => Ok(Self::Archived),
            other => Err(AdaptiveMindError::InvalidInput(format!(
                "unknown knowledge status: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationOutcome {
    Success,
    Failure,
    Neutral,
    Error,
}

impl ObservationOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Neutral => "neutral",
            Self::Error => "error",
        }
    }
}

impl FromStr for ObservationOutcome {
    type Err = AdaptiveMindError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "success" => Ok(Self::Success),
            "failure" => Ok(Self::Failure),
            "neutral" => Ok(Self::Neutral),
            "error" => Ok(Self::Error),
            other => Err(AdaptiveMindError::InvalidInput(format!(
                "unknown outcome: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Project,
    File,
    Module,
    Symbol,
    Dependency,
    Command,
    Tool,
    Config,
    Constraint,
    Issue,
    Solution,
}

impl EntityKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::File => "file",
            Self::Module => "module",
            Self::Symbol => "symbol",
            Self::Dependency => "dependency",
            Self::Command => "command",
            Self::Tool => "tool",
            Self::Config => "config",
            Self::Constraint => "constraint",
            Self::Issue => "issue",
            Self::Solution => "solution",
        }
    }
}

impl FromStr for EntityKind {
    type Err = AdaptiveMindError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "project" => Ok(Self::Project),
            "file" => Ok(Self::File),
            "module" => Ok(Self::Module),
            "symbol" => Ok(Self::Symbol),
            "dependency" => Ok(Self::Dependency),
            "command" => Ok(Self::Command),
            "tool" => Ok(Self::Tool),
            "config" => Ok(Self::Config),
            "constraint" => Ok(Self::Constraint),
            "issue" => Ok(Self::Issue),
            "solution" => Ok(Self::Solution),
            other => Err(AdaptiveMindError::InvalidInput(format!(
                "unknown entity kind: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillState {
    Candidate,
    Validation,
    Approved,
    Active,
    Deprecated,
    Archived,
}

impl SkillState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Candidate => "candidate",
            Self::Validation => "validation",
            Self::Approved => "approved",
            Self::Active => "active",
            Self::Deprecated => "deprecated",
            Self::Archived => "archived",
        }
    }

    pub fn can_transition_to(&self, next: SkillState) -> bool {
        matches!(
            (self, next),
            (Self::Candidate, Self::Validation)
                | (Self::Candidate, Self::Archived)
                | (Self::Validation, Self::Approved)
                | (Self::Validation, Self::Candidate)
                | (Self::Validation, Self::Archived)
                | (Self::Approved, Self::Active)
                | (Self::Approved, Self::Deprecated)
                | (Self::Active, Self::Deprecated)
                | (Self::Active, Self::Validation)
                | (Self::Deprecated, Self::Archived)
                | (Self::Deprecated, Self::Validation)
        )
    }
}

impl fmt::Display for SkillState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SkillState {
    type Err = AdaptiveMindError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "candidate" => Ok(Self::Candidate),
            "validation" => Ok(Self::Validation),
            "approved" => Ok(Self::Approved),
            "active" => Ok(Self::Active),
            "deprecated" => Ok(Self::Deprecated),
            "archived" => Ok(Self::Archived),
            other => Err(AdaptiveMindError::InvalidInput(format!(
                "unknown skill state: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub project_id: String,
    pub agent_name: String,
    pub task_summary: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub status: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub kind: String,
    pub tool_name: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub payload_json: serde_json::Value,
    pub outcome: ObservationOutcome,
    pub created_at: DateTime<Utc>,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub memory_type: MemoryType,
    pub title: String,
    pub content: String,
    pub provenance_json: serde_json::Value,
    pub confidence: f64,
    pub status: KnowledgeStatus,
    pub success_count: i64,
    pub failure_count: i64,
    pub token_estimate: i64,
    pub content_hash: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeVersion {
    pub id: String,
    pub memory_id: String,
    pub version: i64,
    pub title: String,
    pub content: String,
    pub confidence: f64,
    pub status: KnowledgeStatus,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldEntity {
    pub id: String,
    pub project_id: String,
    pub kind: EntityKind,
    pub canonical_key: String,
    pub name: String,
    pub state_json: serde_json::Value,
    pub file_path: Option<String>,
    pub content_hash: Option<String>,
    pub git_rev: Option<String>,
    pub confidence: f64,
    pub status: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldRelation {
    pub id: String,
    pub project_id: String,
    pub source_id: String,
    pub target_id: String,
    pub relation_type: String,
    pub metadata_json: serde_json::Value,
    pub confidence: f64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldTransition {
    pub id: String,
    pub project_id: String,
    pub entity_id: String,
    pub action: String,
    pub preconditions_json: serde_json::Value,
    pub expected_outcome_json: serde_json::Value,
    pub observed_outcome_json: serde_json::Value,
    pub success_count: i64,
    pub failure_count: i64,
    pub last_verified_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillExceptionHandler {
    pub error_pattern: String,
    pub recovery_action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub scope: String,
    pub description: String,
    pub inputs: Vec<String>,
    pub preconditions: Vec<String>,
    pub required_permissions: Vec<String>,
    pub steps: Vec<String>,
    pub expected_result: String,
    pub verification: serde_json::Value,
    pub limitations: Vec<String>,
    pub lifecycle_state: SkillState,
    pub source_experience_ids: Vec<String>,
    pub invalidation_rules: Vec<String>,
    #[serde(default)]
    pub exception_handlers: Vec<SkillExceptionHandler>,
    #[serde(default)]
    pub postconditions: Vec<String>,
    pub success_count: i64,
    pub failure_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl SkillRecord {
    pub fn pass_at_1(&self) -> f64 {
        let total = self.success_count + self.failure_count;
        if total <= 0 {
            0.0
        } else {
            self.success_count as f64 / total as f64
        }
    }

    pub fn pass_pow_k(&self, k: u32) -> f64 {
        self.pass_at_1().powi(k as i32)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStats {
    pub projects: i64,
    pub sessions: i64,
    pub observations: i64,
    pub memories_total: i64,
    pub memories_verified: i64,
    pub memories_negative: i64,
    pub memories_stale: i64,
    pub world_entities: i64,
    pub world_relations: i64,
    pub world_transitions: i64,
    pub skills_total: i64,
    pub skills_active: i64,
    #[serde(default)]
    pub skill_runs_total: i64,
    #[serde(default)]
    pub skill_ratio: f64,
    pub audit_entries: i64,
    pub db_size_bytes: u64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cached_tokens: i64,
}

pub fn estimate_tokens(text: &str) -> i64 {
    // Fast conservative approximation (~4 chars per token for code/English prose).
    ((text.len() as i64) + 3) / 4
}

pub fn hash_text(input: &str) -> String {
    blake3::hash(input.as_bytes()).to_hex().to_string()
}

pub fn hash_bytes(input: &[u8]) -> String {
    blake3::hash(input).to_hex().to_string()
}

pub fn parse_dt(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}
