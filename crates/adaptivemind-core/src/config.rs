use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Result;

pub const DEFAULT_DIR_NAME: &str = ".adaptivemind";
pub const DEFAULT_DB_NAME: &str = "adaptivemind.db";
pub const DEFAULT_CONFIG_NAME: &str = "adaptivemind.toml";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdaptiveMindConfig {
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default)]
    pub learning: LearningConfig,
    #[serde(default)]
    pub retrieval: RetrievalConfig,
    #[serde(default)]
    pub security: SecurityConfig,
    #[serde(default)]
    pub provider: ProviderConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    pub db_path: PathBuf,
    pub retention_days: u32,
    pub max_observations_per_session: usize,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            db_path: PathBuf::from(DEFAULT_DIR_NAME).join(DEFAULT_DB_NAME),
            retention_days: 180,
            max_observations_per_session: 10_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningConfig {
    pub enabled: bool,
    pub mode: LearningMode,
    pub min_skill_occurrences: usize,
    pub max_llm_tokens_per_run: u32,
}

impl Default for LearningConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: LearningMode::Deterministic,
            min_skill_occurrences: 2,
            max_llm_tokens_per_run: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningMode {
    Deterministic,
    LocalLlm,
    ExternalLlm,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalConfig {
    pub default_max_tokens: i64,
    pub default_limit: usize,
    pub min_confidence: f64,
    pub include_global: bool,
    pub graph_hops: usize,
}

impl Default for RetrievalConfig {
    fn default() -> Self {
        Self {
            default_max_tokens: 1200,
            default_limit: 12,
            min_confidence: 0.25,
            include_global: true,
            graph_hops: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    pub redact_secrets: bool,
    pub frame_untrusted_memory: bool,
    pub allow_skill_shell_exec: bool,
    pub allowed_validation_commands: Vec<String>,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            redact_secrets: true,
            frame_untrusted_memory: true,
            allow_skill_shell_exec: false,
            allowed_validation_commands: vec![
                "cargo test".into(),
                "cargo check".into(),
                "git status".into(),
                "git rev-parse".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub max_concurrency: usize,
    pub timeout_secs: u64,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            kind: ProviderKind::None,
            base_url: None,
            model: None,
            max_concurrency: 1,
            timeout_secs: 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    None,
    Ollama,
    OpenaiCompatible,
}

impl AdaptiveMindConfig {
    pub fn load_or_default(workspace_root: &Path) -> Result<Self> {
        let cfg_path = workspace_root
            .join(DEFAULT_DIR_NAME)
            .join(DEFAULT_CONFIG_NAME);
        if cfg_path.exists() {
            let raw = fs::read_to_string(&cfg_path)?;
            let mut cfg: Self = toml::from_str(&raw)?;
            if cfg.storage.db_path.is_relative() {
                cfg.storage.db_path = workspace_root.join(&cfg.storage.db_path);
            }
            Ok(cfg)
        } else {
            let mut cfg = Self::default();
            cfg.storage.db_path = workspace_root.join(&cfg.storage.db_path);
            Ok(cfg)
        }
    }

    pub fn save(&self, workspace_root: &Path) -> Result<PathBuf> {
        let dir = workspace_root.join(DEFAULT_DIR_NAME);
        fs::create_dir_all(&dir)?;
        let cfg_path = dir.join(DEFAULT_CONFIG_NAME);
        let serialized = toml::to_string_pretty(self)?;
        fs::write(&cfg_path, serialized)?;
        Ok(cfg_path)
    }

    pub fn default_config_path(workspace_root: &Path) -> PathBuf {
        workspace_root
            .join(DEFAULT_DIR_NAME)
            .join(DEFAULT_CONFIG_NAME)
    }

    pub fn default_db_path(workspace_root: &Path) -> PathBuf {
        workspace_root.join(DEFAULT_DIR_NAME).join(DEFAULT_DB_NAME)
    }
}
