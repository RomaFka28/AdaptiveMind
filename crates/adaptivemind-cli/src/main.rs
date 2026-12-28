mod desktop;
use adaptivemind_core::benchmark::run_comparative_benchmark;
use adaptivemind_core::config::AdaptiveMindConfig;
use adaptivemind_core::consolidation::ConsolidationEngine;
use adaptivemind_core::learning::LearningEngine;
use adaptivemind_core::observation::{NewObservation, ObservationEngine};
use adaptivemind_core::retrieval::{RetrievalEngine, RetrievalQuery};
use adaptivemind_core::skills::{NewSkill, SkillEngine};
use adaptivemind_core::storage::{ExportBundle, Storage};
use adaptivemind_core::types::{MemoryType, ObservationOutcome, SkillState};
use adaptivemind_core::validation::ValidationEngine;
use adaptivemind_core::world_model::WorldModelEngine;
use adaptivemind_providers::{EmbeddingProvider, LocalHashEmbeddingProvider};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use clap::{Parser, Subcommand};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "adaptivemind",
    version,
    about = "AdaptiveMind — Local continual learning & symbolic world model infrastructure for AI agents"
)]
struct Cli {
    /// Workspace root directory (defaults to current directory)
    #[arg(long, global = true, default_value = ".")]
    workspace: PathBuf,

    /// Emit machine-readable JSON output
    #[arg(long, global = true)]
    json: bool,

    /// Use global database at <HOME|USERPROFILE>/.adaptivemind/adaptivemind.db
    #[arg(long, global = true)]
    global_db: bool,

    /// Explicit SQLite database path override (takes precedence over --global-db)
    #[arg(long, global = true)]
    db_path: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize AdaptiveMind database and config in the workspace
    Init {
        #[arg(long)]
        name: Option<String>,
    },
    /// Install agent adapter configs safely (always creates a timestamped backup)
    Install {
        #[arg(long, default_value = "all")]
        target: String,
        #[arg(long, default_value = "project")]
        scope: String,
        #[arg(long)]
        config_home: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Remove AdaptiveMind entries from agent configs (creates a backup first)
    Uninstall {
        #[arg(long, default_value = "all")]
        target: String,
        #[arg(long, default_value = "project")]
        scope: String,
        #[arg(long)]
        config_home: Option<PathBuf>,
        #[arg(long)]
        yes: bool,
    },
    /// Verify MCP initialization and tool discovery using the shared database
    CheckMcp,
    /// Check SQLite integrity, FTS5, config, git, and security settings
    Doctor,
    /// Show workspace initialization status and high-level counts
    Status,
    /// Start the STDIO MCP server (8 consolidated tools)
    Mcp,
    /// Print detailed memory, world-model, skill, and token statistics
    Stats {
        #[arg(long)]
        global: bool,
    },
    /// Run continual learning and optional memory consolidation
    Learn {
        #[arg(long)]
        session_id: Option<String>,
        #[arg(long)]
        consolidate: bool,
        #[arg(long, default_value_t = 30)]
        archive_after_days: i64,
    },
    /// Search memories using hybrid FTS5 + identifier + embedding ranking
    Search {
        query: String,
        #[arg(long)]
        memory_type: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 1200)]
        max_tokens: i64,
    },
    /// Manage learned procedural skills
    Skills {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Verify project file hashes, git HEAD drift, and expired memories
    Verify,
    /// Run the deterministic A/B/C/D comparative benchmark suite
    Benchmark,
    /// Export memories and project metadata to a JSON bundle
    Export {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        global: bool,
    },
    /// Import memories from a JSON bundle
    Import {
        #[arg(long)]
        input: PathBuf,
    },
    /// Create a consistent SQLite backup snapshot (VACUUM INTO)
    Backup {
        #[arg(long)]
        out: PathBuf,
    },
    /// Restore database from a backup file
    Restore {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        yes: bool,
    },
    /// Delete all stored AdaptiveMind data (or only the current workspace with --project-only)
    Reset {
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        project_only: bool,
    },
    /// Prune old observations, audit entries, archived memories, removed entities, and inactive sessions
    Prune {
        /// Override retention_days from config
        #[arg(long)]
        days: Option<u32>,
        /// Run WAL checkpoint + VACUUM after pruning to reclaim disk space
        #[arg(long)]
        vacuum: bool,
    },
    /// List or clean up projects registered in the database
    Projects {
        /// Delete a single project by id or name (requires --yes)
        #[arg(long)]
        delete: Option<String>,
        /// Delete all projects whose root directory no longer exists on disk (requires --yes)
        #[arg(long)]
        prune_missing: bool,
        #[arg(long)]
        yes: bool,
    },
    /// Show or validate the active configuration
    Config {
        #[arg(long)]
        write_default: bool,
    },
    /// Internal hook event ingestion endpoint (reads JSON from stdin, exits 0 gracefully)
    HookIngest {
        #[arg(long, default_value = "generic")]
        source: String,
        #[arg(long, default_value = "hook_event")]
        event: String,
    },
}

#[derive(Subcommand)]
enum SkillAction {
    List {
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        query: Option<String>,
    },
    Propose {
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: String,
        #[arg(long = "step")]
        steps: Vec<String>,
    },
    Validate {
        id: String,
    },
    Approve {
        id: String,
    },
    Transition {
        id: String,
        state: String,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    // CRITICAL: For MCP mode, tracing must strictly target stderr so stdout remains clean JSON-RPC.
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .with_ansi(false)
        .init();

    if let Err(err) = run(cli).await {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let root = cli
        .workspace
        .canonicalize()
        .unwrap_or_else(|_| cli.workspace.clone());
    let json = cli.json;
    let global_db = cli.global_db;
    let db_path = cli.db_path.clone();

    match cli.command {
        Commands::Init { name } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let cfg_path = cfg.save(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let proj_name = name.unwrap_or_else(|| {
                root.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace")
                    .to_string()
            });
            let proj = storage.ensure_project(&proj_name, &root)?;
            let scan = WorldModelEngine::new(storage).scan_workspace(&proj.id, &root, 2000)?;
            print_output(
                json,
                serde_json::json!({
                    "initialized": true,
                    "project": proj,
                    "config_path": cfg_path,
                    "db_path": cfg.storage.db_path,
                    "scan": scan,
                }),
                &format!(
                    "Initialized AdaptiveMind for '{}' ({} files scanned, {} deps, {} symbols)\nConfig: {}\nDB: {}",
                    proj.name,
                    scan.files_scanned,
                    scan.dependencies_found,
                    scan.symbols_found,
                    cfg_path.display(),
                    cfg.storage.db_path.display()
                ),
            );
        }
        Commands::Install {
            target,
            scope,
            config_home,
            dry_run,
            yes,
        } => {
            if !dry_run && !yes {
                bail!("refusing to modify config files without --yes (preview with --dry-run)");
            }
            let base = resolve_adapter_base(&root, &scope, config_home.as_deref())?;
            let bin = std::env::current_exe()
                .map(|p| clean_display_path(&p))
                .unwrap_or_else(|_| "adaptivemind".to_string());
            let mut actions = Vec::new();

            if target == "codex" || target == "all" {
                let codex_dir = desktop::codex_dir(&base, &scope, config_home.is_some());
                let cfg_file = codex_dir.join("config.toml");
                let shared = scope == "global";
                let args = if shared {
                    vec!["mcp".to_owned(), "--global-db".to_owned()]
                } else {
                    vec![
                        "mcp".to_owned(),
                        "--workspace".to_owned(),
                        clean_display_path(&root),
                    ]
                };
                let snippet = format!(
                    "\n# BEGIN ADAPTIVEMIND\n[mcp_servers.adaptivemind]\ncommand = {}\nargs = {}\n# END ADAPTIVEMIND\n",
                    serde_json::to_string(&bin)?,serde_json::to_string(&args)?
                );
                let hooks_file = codex_dir.join("hooks.json");
                if hooks_file.exists() {
                    serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(
                        &fs::read(&hooks_file)?,
                    )?;
                }
                actions.push(apply_managed_block(&cfg_file, &snippet, dry_run)?);
                if shared {
                    actions.push(desktop::skill(&base, dry_run)?);
                }
                actions.push(merge_codex_hooks(
                    &hooks_file,
                    &bin,
                    &root,
                    shared,
                    dry_run,
                )?);
            }

            if target == "opencode" || target == "all" {
                let oc_file = resolve_opencode_config_path(&base, &scope);
                let mut obj = if oc_file.exists() {
                    let raw = fs::read_to_string(&oc_file).unwrap_or_else(|_| "{}".into());
                    serde_json::from_str::<serde_json::Value>(&raw).unwrap_or(serde_json::json!({}))
                } else {
                    serde_json::json!({})
                };
                if let Some(map) = obj.as_object_mut() {
                    let mcp = map.entry("mcp").or_insert_with(|| serde_json::json!({}));
                    if let Some(mcp_map) = mcp.as_object_mut() {
                        // Matches OpenCode v0.0.0-dev-1608 schema: mcp.servers.<name>
                        let servers = mcp_map
                            .entry("servers")
                            .or_insert_with(|| serde_json::json!({}));
                        if let Some(srv_map) = servers.as_object_mut() {
                            srv_map.insert(
                                "adaptivemind".to_string(),
                                serde_json::json!({
                                    "type": "local",
                                    "command": [bin, "mcp", "--workspace", clean_display_path(&root)]
                                }),
                            );
                        }
                    }
                }
                actions.push(write_json_with_backup(&oc_file, &obj, dry_run)?);
            }

            if target == "antigravity" || target == "all" {
                if scope == "global" {
                    actions.extend(desktop::antigravity(&base, &bin, dry_run)?);
                } else {
                    let ag_dir = base.join(".antigravity");
                    let ag_file = ag_dir.join("adaptivemind-mcp.json");
                    let ag_json = serde_json::json!({
                        "mcpServers": {
                            "adaptivemind": {
                                "command": bin,
                                "args": ["mcp", "--workspace", root.to_string_lossy().replace('\\', "/")]
                            }
                        }
                    });
                    actions.push(write_json_with_backup(&ag_file, &ag_json, dry_run)?);
                }
            }

            print_output(
                json,
                serde_json::json!({"dry_run": dry_run, "actions": actions}),
                &actions.join("\n"),
            );
        }
        Commands::Uninstall {
            target,
            scope,
            config_home,
            yes,
        } => {
            if !yes {
                bail!("refusing to modify config files without --yes");
            }
            let base = resolve_adapter_base(&root, &scope, config_home.as_deref())?;
            let mut actions = Vec::new();
            if target == "codex" || target == "all" {
                let dir = desktop::codex_dir(&base, &scope, config_home.is_some());
                let cfg_file = dir.join("config.toml");
                if scope == "global" {
                    desktop::remove_skill(&base)?;
                }
                if cfg_file.exists() {
                    let bak = backup_file(&cfg_file)?;
                    let raw = fs::read_to_string(&cfg_file)?;
                    let cleaned = strip_managed_block(&raw);
                    fs::write(&cfg_file, cleaned)?;
                    actions.push(format!(
                        "Removed AdaptiveMind block from {} (backup: {})",
                        cfg_file.display(),
                        bak.display()
                    ));
                }
                let hooks_file = dir.join("hooks.json");
                if hooks_file.exists() {
                    actions.push(strip_codex_hooks(&hooks_file)?);
                }
            }
            if target == "opencode" || target == "all" {
                let oc_file = resolve_opencode_config_path(&base, &scope);
                if oc_file.exists() {
                    let bak = backup_file(&oc_file)?;
                    let raw = fs::read_to_string(&oc_file)?;
                    let mut val: serde_json::Value =
                        serde_json::from_str(&raw).unwrap_or(serde_json::json!({}));
                    if let Some(mcp_map) = val.get_mut("mcp").and_then(|v| v.as_object_mut()) {
                        mcp_map.remove("adaptivemind");
                        if let Some(srv_map) =
                            mcp_map.get_mut("servers").and_then(|v| v.as_object_mut())
                        {
                            srv_map.remove("adaptivemind");
                        }
                    }
                    fs::write(&oc_file, serde_json::to_string_pretty(&val)?)?;
                    actions.push(format!(
                        "Removed AdaptiveMind MCP entry from {} (backup: {})",
                        oc_file.display(),
                        bak.display()
                    ));
                }
            }
            if target == "antigravity" || target == "all" {
                if scope == "global" {
                    desktop::remove_plugin(&base)?;
                }
                let ag_file = base.join(".antigravity").join("adaptivemind-mcp.json");
                if ag_file.exists() {
                    let bak = backup_file(&ag_file)?;
                    fs::remove_file(&ag_file)?;
                    actions.push(format!(
                        "Removed {} (backup: {})",
                        ag_file.display(),
                        bak.display()
                    ));
                }
            }
            print_output(
                json,
                serde_json::json!({"actions": actions}),
                &if actions.is_empty() {
                    "Nothing to uninstall.".to_string()
                } else {
                    actions.join("\n")
                },
            );
        }
        Commands::Doctor => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let (db_ok, db_msg) = storage.integrity_check()?;
            let git_ok = std::process::Command::new("git")
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            let cfg_exists = AdaptiveMindConfig::default_config_path(&root).exists();
            let report = serde_json::json!({
                "healthy": db_ok,
                "sqlite": {"ok": db_ok, "detail": db_msg},
                "git_available": git_ok,
                "config_exists": cfg_exists,
                "db_path": cfg.storage.db_path,
                "security": {
                    "redact_secrets": cfg.security.redact_secrets,
                    "frame_untrusted_memory": cfg.security.frame_untrusted_memory,
                    "allow_skill_shell_exec": cfg.security.allow_skill_shell_exec,
                }
            });
            print_output(
                json,
                report,
                &format!(
                    "AdaptiveMind Doctor\n  SQLite/FTS5: {} ({})\n  Git: {}\n  Config file: {}\n  Secret redaction: {}\n  Skill shell exec: {}",
                    if db_ok { "OK" } else { "FAIL" },
                    db_msg,
                    if git_ok { "available" } else { "missing" },
                    if cfg_exists { "present" } else { "default" },
                    cfg.security.redact_secrets,
                    cfg.security.allow_skill_shell_exec
                ),
            );
        }
        Commands::Status => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let proj = storage.get_project_by_root(&root)?;
            let stats = storage.stats(proj.as_ref().map(|p| p.id.as_str()))?;
            print_output(
                json,
                serde_json::json!({
                    "initialized": proj.is_some(),
                    "project": proj,
                    "stats": stats,
                }),
                &format!(
                    "AdaptiveMind Status ({})\n  Memories: {} ({} verified, {} negative, {} stale)\n  World Model: {} entities, {} relations, {} transitions\n  Skills: {} total ({} active)\n  Sessions: {}, Observations: {}",
                    root.display(),
                    stats.memories_total,
                    stats.memories_verified,
                    stats.memories_negative,
                    stats.memories_stale,
                    stats.world_entities,
                    stats.world_relations,
                    stats.world_transitions,
                    stats.skills_total,
                    stats.skills_active,
                    stats.sessions,
                    stats.observations
                ),
            );
        }
        Commands::CheckMcp => desktop::check_mcp()?,
        Commands::Mcp => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let effective_db_path = resolve_db_path(global_db, db_path.as_deref(), &cfg)?;
            if let Some(parent) = effective_db_path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            let storage = Storage::open(&effective_db_path)?;
            let proj_name = root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace");
            let proj = storage.ensure_project(proj_name, &root)?;
            adaptivemind_mcp::run_stdio_server(storage, cfg, root, proj.id).await?;
        }
        Commands::Stats { global } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let effective_db_path = resolve_db_path(global_db, db_path.as_deref(), &cfg)?;
            let storage = Storage::open(&effective_db_path)?;
            let pid = if global {
                None
            } else {
                storage.get_project_by_root(&root)?.map(|p| p.id)
            };
            let stats = storage.stats(pid.as_deref())?;
            print_output(
                json,
                serde_json::to_value(&stats)?,
                &serde_json::to_string_pretty(&stats)?,
            );
        }
        Commands::Learn {
            session_id,
            consolidate,
            archive_after_days,
        } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let proj = storage.ensure_project(
                root.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace"),
                &root,
            )?;
            let lrep = LearningEngine::new(storage.clone()).run_deterministic(
                &proj.id,
                session_id.as_deref(),
                cfg.learning.min_skill_occurrences,
                cfg.security.allow_skill_shell_exec,
            )?;
            let crep = if consolidate {
                Some(ConsolidationEngine::new(storage).run(Some(&proj.id), archive_after_days)?)
            } else {
                None
            };
            print_output(
                json,
                serde_json::json!({"learning": lrep, "consolidation": crep}),
                &format!(
                    "Learned from {} observations: +{} memories ({} negative), {} transitions, {} skill candidates, {} contradictions ({} ms, {} LLM tokens)",
                    lrep.observations_processed,
                    lrep.memories_created,
                    lrep.negative_memories_created,
                    lrep.world_transitions_updated,
                    lrep.skill_candidates_proposed,
                    lrep.contradictions_detected,
                    lrep.elapsed_ms,
                    lrep.learning_tokens_used
                ),
            );
        }
        Commands::Search {
            query,
            memory_type,
            limit,
            max_tokens,
        } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let pid = storage.get_project_by_root(&root)?.map(|p| p.id);
            let mtypes = memory_type
                .as_deref()
                .and_then(|s| s.parse::<MemoryType>().ok())
                .map(|t| vec![t]);
            let emb = LocalHashEmbeddingProvider::default().embed(&query).ok();
            let res = RetrievalEngine::new(storage).search(&RetrievalQuery {
                query: query.clone(),
                project_id: pid,
                include_global: cfg.retrieval.include_global,
                memory_types: mtypes,
                limit,
                max_tokens,
                min_confidence: cfg.retrieval.min_confidence,
                frame_untrusted: cfg.security.frame_untrusted_memory,
                query_embedding: emb,
            })?;
            let human = if res.items.is_empty() {
                "No matching memories found.".to_string()
            } else {
                res.items
                    .iter()
                    .map(|i| {
                        format!(
                            "[score={:.3} | {} | {}] {}\n  {}",
                            i.score,
                            i.memory.memory_type.as_str(),
                            i.match_reason,
                            i.memory.title,
                            i.memory.content
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            print_output(json, serde_json::to_value(&res)?, &human);
        }
        Commands::Skills { action } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let proj = storage.ensure_project(
                root.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace"),
                &root,
            )?;
            let sk = SkillEngine::new(storage);
            match action {
                SkillAction::List { state, query } => {
                    let st = state.as_deref().and_then(|s| s.parse::<SkillState>().ok());
                    let list = sk.list(Some(&proj.id), true, st, query.as_deref())?;
                    let human = if list.is_empty() {
                        "No skills recorded.".to_string()
                    } else {
                        list.iter()
                            .map(|s| {
                                format!(
                                    "{} [{}] v{} — {}",
                                    s.id, s.lifecycle_state, s.version, s.name
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    print_output(json, serde_json::to_value(&list)?, &human);
                }
                SkillAction::Propose {
                    name,
                    description,
                    steps,
                } => {
                    let rec = sk.propose(
                        NewSkill {
                            project_id: Some(proj.id),
                            name,
                            scope: "project".into(),
                            description,
                            inputs: vec![],
                            preconditions: vec![],
                            required_permissions: vec!["read:workspace".into()],
                            steps,
                            expected_result: String::new(),
                            verification: serde_json::json!({}),
                            limitations: vec![],
                            source_experience_ids: vec![],
                            invalidation_rules: vec![],
                            exception_handlers: vec![],
                            postconditions: vec![],
                        },
                        cfg.security.allow_skill_shell_exec,
                    )?;
                    print_output(
                        json,
                        serde_json::to_value(&rec)?,
                        &format!(
                            "Proposed skill '{}' ({}) in state {}",
                            rec.name, rec.id, rec.lifecycle_state
                        ),
                    );
                }
                SkillAction::Validate { id } => {
                    let (rec, ok, issues) =
                        sk.validate(&id, cfg.security.allow_skill_shell_exec)?;
                    print_output(
                        json,
                        serde_json::json!({"skill": rec, "valid": ok, "issues": issues}),
                        &format!("Skill {} valid={} issues={:?}", rec.name, ok, issues),
                    );
                }
                SkillAction::Approve { id } => {
                    let rec = sk.approve_and_activate(&id, cfg.security.allow_skill_shell_exec)?;
                    print_output(
                        json,
                        serde_json::to_value(&rec)?,
                        &format!(
                            "Skill '{}' approved and activated (state={}, pass^4={:.3})",
                            rec.name,
                            rec.lifecycle_state,
                            rec.pass_pow_k(4)
                        ),
                    );
                }
                SkillAction::Transition { id, state } => {
                    let target: SkillState = state.parse()?;
                    let rec = sk.transition(&id, target)?;
                    print_output(
                        json,
                        serde_json::to_value(&rec)?,
                        &format!(
                            "Skill '{}' transitioned to {}",
                            rec.name, rec.lifecycle_state
                        ),
                    );
                }
            }
        }
        Commands::Verify => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let proj = storage.ensure_project(
                root.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("workspace"),
                &root,
            )?;
            let rep = ValidationEngine::new(storage).verify_project(&proj.id, &root)?;
            print_output(
                json,
                serde_json::to_value(&rep)?,
                &format!(
                    "Verified {} entities: {} valid, {} stale ({} missing, {} hash mismatches, {} git drifts, {} expired memories)",
                    rep.checked_entities,
                    rep.valid_entities,
                    rep.stale_entities,
                    rep.missing_files.len(),
                    rep.hash_mismatches.len(),
                    rep.git_rev_drifts,
                    rep.expired_memories_marked_stale
                ),
            );
        }
        Commands::Benchmark => {
            let report = run_comparative_benchmark()?;
            let mut lines = vec![format!("Methodology: {}", report.methodology)];
            for m in &report.modes {
                lines.push(format!(
                    "  {} | avg_ctx_tok={:.1} | learn_tok={} | avg_lat={:.1}us | repeated_err={} | tool_calls={}",
                    m.mode,
                    m.avg_context_tokens,
                    m.learning_tokens,
                    m.avg_retrieval_latency_us,
                    m.estimated_repeated_errors,
                    m.estimated_tool_calls
                ));
            }
            print_output(json, serde_json::to_value(&report)?, &lines.join("\n"));
        }
        Commands::Export { out, global } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let pid = if global {
                None
            } else {
                storage.get_project_by_root(&root)?.map(|p| p.id)
            };
            let bundle = storage.export_bundle(pid.as_deref())?;
            fs::write(&out, serde_json::to_string_pretty(&bundle)?)?;
            print_output(
                json,
                serde_json::json!({"exported": bundle.memories.len(), "path": out}),
                &format!(
                    "Exported {} memories to {}",
                    bundle.memories.len(),
                    out.display()
                ),
            );
        }
        Commands::Import { input } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            let raw = fs::read_to_string(&input)?;
            let bundle: ExportBundle = serde_json::from_str(&raw)?;
            let count = storage.import_bundle(&bundle)?;
            print_output(
                json,
                serde_json::json!({"imported": count}),
                &format!("Imported {count} memories from {}", input.display()),
            );
        }
        Commands::Backup { out } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let storage = Storage::open(&cfg.storage.db_path)?;
            storage.backup_to(&out)?;
            print_output(
                json,
                serde_json::json!({"backup": out}),
                &format!("Backup saved to {}", out.display()),
            );
        }
        Commands::Restore { input, yes } => {
            if !yes {
                bail!("refusing to overwrite database without --yes");
            }
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            Storage::restore_from_file(&input, &cfg.storage.db_path)?;
            print_output(
                json,
                serde_json::json!({"restored_from": input, "db_path": cfg.storage.db_path}),
                &format!(
                    "Restored {} from {}",
                    cfg.storage.db_path.display(),
                    input.display()
                ),
            );
        }
        Commands::Reset { yes, project_only } => {
            if !yes {
                bail!("refusing to erase AdaptiveMind data without --yes");
            }
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let effective_db_path = resolve_db_path(global_db, db_path.as_deref(), &cfg)?;
            let storage = Storage::open(&effective_db_path)?;
            if project_only {
                let deleted = match storage.get_project_by_root(&root)? {
                    Some(proj) => storage.delete_project(&proj.id)?,
                    None => false,
                };
                print_output(
                    json,
                    serde_json::json!({"reset": deleted, "project_only": true}),
                    if deleted {
                        "Current workspace project data has been deleted."
                    } else {
                        "No matching project found for current workspace."
                    },
                );
            } else {
                storage.reset_all()?;
                print_output(
                    json,
                    serde_json::json!({"reset": true, "project_only": false}),
                    "All AdaptiveMind data has been cleared.",
                );
            }
        }
        Commands::Prune { days, vacuum } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let effective_db_path = resolve_db_path(global_db, db_path.as_deref(), &cfg)?;
            let storage = Storage::open(&effective_db_path)?;
            let retention = days.unwrap_or(cfg.storage.retention_days);
            let report = storage.prune_old_data(retention)?;
            if vacuum {
                storage.vacuum()?;
            }
            print_output(
                json,
                serde_json::json!({
                    "retention_days": retention,
                    "vacuumed": vacuum,
                    "report": report,
                }),
                &format!(
                    "Pruned (>{retention}d): observations={}, audit={}, archived_memories={}, sessions={}, removed_entities={}, vacuumed={vacuum}",
                    report.observations_deleted,
                    report.audit_entries_deleted,
                    report.archived_memories_deleted,
                    report.sessions_deleted,
                    report.removed_entities_deleted
                ),
            );
        }
        Commands::Projects {
            delete,
            prune_missing,
            yes,
        } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            let effective_db_path = resolve_db_path(global_db, db_path.as_deref(), &cfg)?;
            let storage = Storage::open(&effective_db_path)?;
            if let Some(target) = delete {
                if !yes {
                    bail!("refusing to delete project '{target}' without --yes");
                }
                let projects = storage.list_projects()?;
                let matched = projects
                    .into_iter()
                    .find(|p| p.id == target || p.name == target)
                    .ok_or_else(|| anyhow::anyhow!("project not found: {target}"))?;
                let removed = storage.delete_project(&matched.id)?;
                print_output(
                    json,
                    serde_json::json!({"deleted": removed, "project": matched}),
                    &format!("Deleted project '{}' ({})", matched.name, matched.id),
                );
            } else if prune_missing {
                if !yes {
                    bail!("refusing to prune missing projects without --yes");
                }
                let deleted = storage.prune_missing_projects()?;
                print_output(
                    json,
                    serde_json::json!({"deleted_projects": deleted}),
                    &format!("Pruned {} missing project(s).", deleted.len()),
                );
            } else {
                let projects = storage.list_projects()?;
                let items: Vec<serde_json::Value> = projects
                    .iter()
                    .map(|p| {
                        serde_json::json!({
                            "id": p.id,
                            "name": p.name,
                            "root_path": p.root_path,
                            "exists_on_disk": Path::new(&p.root_path).exists(),
                            "updated_at": p.updated_at,
                        })
                    })
                    .collect();
                let mut lines = Vec::new();
                for p in &projects {
                    let exists = if Path::new(&p.root_path).exists() {
                        "ok"
                    } else {
                        "missing"
                    };
                    lines.push(format!(
                        "[{exists}] {} ({}) — {}",
                        p.name, p.id, p.root_path
                    ));
                }
                print_output(
                    json,
                    serde_json::json!({"projects": items}),
                    &if lines.is_empty() {
                        "No projects registered.".into()
                    } else {
                        lines.join("\n")
                    },
                );
            }
        }
        Commands::Config { write_default } => {
            let cfg = AdaptiveMindConfig::load_or_default(&root)?;
            if write_default {
                let p = cfg.save(&root)?;
                print_output(
                    json,
                    serde_json::json!({"saved": p}),
                    &format!("Saved config to {}", p.display()),
                );
            } else {
                let text = toml::to_string_pretty(&cfg)?;
                print_output(json, serde_json::to_value(&cfg)?, &text);
            }
        }
        Commands::HookIngest { source, event } => {
            // Loop-prevention guard: never recursively ingest hook events spawned by AdaptiveMind.
            if std::env::var("ADAPTIVEMIND_HOOK_ACTIVE").as_deref() == Ok("1") {
                return Ok(());
            }
            let mut buf = String::new();
            let _ = io::stdin().read_to_string(&mut buf);
            let payload: serde_json::Value =
                serde_json::from_str(&buf).unwrap_or_else(|_| serde_json::json!({"raw": buf}));

            // Graceful best-effort ingest so hooks never break host agents.
            if let Ok(cfg) = AdaptiveMindConfig::load_or_default(&root) {
                if let Ok(storage) = resolve_db_path(global_db, db_path.as_deref(), &cfg)
                    .and_then(|path| Storage::open(&path).map_err(Into::into))
                {
                    if let Ok(proj) = storage.ensure_project(
                        root.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("workspace"),
                        &root,
                    ) {
                        let obs_engine = ObservationEngine::new(storage.clone());
                        if let Ok(sess) = obs_engine.ensure_latest_session(&proj.id, &source) {
                            let tool_name = payload
                                .get("tool_name")
                                .or_else(|| payload.get("tool"))
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            let command = payload
                                .get("command")
                                .or_else(|| {
                                    payload.get("tool_input").and_then(|t| t.get("command"))
                                })
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            let exit_code = payload
                                .get("exit_code")
                                .and_then(|v| v.as_i64())
                                .map(|c| c as i32);
                            let outcome = if exit_code == Some(0) {
                                ObservationOutcome::Success
                            } else if exit_code.is_some() {
                                ObservationOutcome::Failure
                            } else {
                                ObservationOutcome::Neutral
                            };
                            let _ = obs_engine.record(
                                NewObservation {
                                    session_id: sess.id,
                                    project_id: proj.id.clone(),
                                    kind: event.clone(),
                                    tool_name,
                                    command,
                                    exit_code,
                                    payload_json: payload,
                                    outcome,
                                },
                                cfg.storage.max_observations_per_session,
                            );
                            if event == "stop" {
                                let _ = LearningEngine::new(storage).run_deterministic(
                                    &proj.id,
                                    None,
                                    cfg.learning.min_skill_occurrences,
                                    cfg.security.allow_skill_shell_exec,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn print_output(json: bool, value: serde_json::Value, human: &str) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
        );
    } else {
        println!("{human}");
    }
}

fn resolve_db_path(
    global_db: bool,
    db_path: Option<&Path>,
    cfg: &AdaptiveMindConfig,
) -> Result<PathBuf> {
    if let Some(explicit) = db_path {
        return Ok(explicit.to_path_buf());
    }
    if global_db {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .context("HOME or USERPROFILE environment variable must be set for --global-db")?;
        return Ok(PathBuf::from(home)
            .join(".adaptivemind")
            .join("adaptivemind.db"));
    }
    Ok(cfg.storage.db_path.clone())
}

fn clean_display_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    s.strip_prefix("//?/").unwrap_or(&s).to_string()
}

fn resolve_opencode_config_path(base: &Path, scope: &str) -> PathBuf {
    if scope == "global" {
        base.join(".config").join("opencode").join("opencode.json")
    } else {
        base.join("opencode.json")
    }
}

fn resolve_adapter_base(root: &Path, scope: &str, config_home: Option<&Path>) -> Result<PathBuf> {
    if let Some(ch) = config_home {
        return Ok(ch.to_path_buf());
    }
    if scope == "global" {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return Ok(PathBuf::from(home));
        }
        bail!("cannot determine home directory for global scope");
    }
    Ok(root.to_path_buf())
}

fn backup_file(path: &Path) -> Result<PathBuf> {
    let ts = Utc::now().format("%Y%m%dT%H%M%S%fZ");
    let bak = path.with_extension(format!("bak.{ts}"));
    fs::copy(path, &bak).with_context(|| format!("failed to backup {}", path.display()))?;
    Ok(bak)
}

fn apply_managed_block(path: &Path, snippet: &str, dry_run: bool) -> Result<String> {
    let existing = if path.exists() {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    let updated = format!("{}{}", strip_managed_block(&existing).trim_end(), snippet);
    toml::from_str::<toml::Table>(&updated)
        .with_context(|| format!("invalid or conflicting MCP config in {}", path.display()))?;
    if dry_run {
        return Ok(format!("[dry-run] Would update {}", path.display()));
    }
    if existing == updated {
        return Ok(format!("Already configured {}", path.display()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        backup_file(path)?;
    }
    fs::write(path, updated)?;
    Ok(format!(
        "Updated {} (backup created if pre-existing)",
        path.display()
    ))
}

fn strip_managed_block(raw: &str) -> String {
    let begin = "# BEGIN ADAPTIVEMIND";
    let end = "# END ADAPTIVEMIND";
    if let (Some(b), Some(e)) = (raw.find(begin), raw.find(end)) {
        let after = e + end.len();
        let tail = raw[after..]
            .trim_start_matches('\n')
            .trim_start_matches('\r');
        format!("{}{}", &raw[..b], tail)
    } else {
        raw.to_string()
    }
}

fn is_adaptivemind_hook_entry(entry: &serde_json::Value) -> bool {
    entry
        .get("hooks")
        .and_then(|h| h.as_array())
        .map(|arr| {
            arr.iter().any(|item| {
                item.get("command")
                    .and_then(|c| c.as_str())
                    .map(|s| s.contains("adaptivemind") && s.contains("hook-ingest"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn merge_codex_hooks(
    path: &Path,
    bin: &str,
    root: &Path,
    shared: bool,
    dry_run: bool,
) -> Result<String> {
    if dry_run {
        return Ok(format!(
            "[dry-run] Would deep-merge hooks in {}",
            path.display()
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut doc = if path.exists() {
        let _ = backup_file(path)?;
        let raw = fs::read_to_string(path)?;
        serde_json::from_str::<serde_json::Value>(&raw).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    let flags = if shared {
        "--global-db".to_string()
    } else {
        format!("--workspace \"{}\"", clean_display_path(root))
    };
    let desired = [
        ("PostToolUse", "post_tool_use"),
        ("PostToolUseFailure", "post_tool_use_failure"),
        ("Stop", "stop"),
    ];

    if let Some(doc_obj) = doc.as_object_mut() {
        let hooks = doc_obj
            .entry("hooks")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(hooks_map) = hooks.as_object_mut() {
            for (event_key, event_arg) in desired {
                let list = hooks_map
                    .entry(event_key)
                    .or_insert_with(|| serde_json::json!([]));
                if let Some(arr) = list.as_array_mut() {
                    arr.retain(|entry| !is_adaptivemind_hook_entry(entry));
                    arr.push(serde_json::json!({
                        "matcher": "*",
                        "hooks": [{
                            "type": "command",
                            "command": format!("\"{bin}\" hook-ingest --source codex --event {event_arg} {flags}")
                        }]
                    }));
                }
            }
        }
    }

    fs::write(path, serde_json::to_string_pretty(&doc)?)?;
    Ok(format!(
        "Deep-merged AdaptiveMind hooks into {} (backup created if pre-existing)",
        path.display()
    ))
}

fn strip_codex_hooks(path: &Path) -> Result<String> {
    let bak = backup_file(path)?;
    let raw = fs::read_to_string(path)?;
    let mut doc: serde_json::Value =
        serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(hooks_map) = doc.get_mut("hooks").and_then(|v| v.as_object_mut()) {
        for (_event, val) in hooks_map.iter_mut() {
            if let Some(arr) = val.as_array_mut() {
                arr.retain(|entry| !is_adaptivemind_hook_entry(entry));
            }
        }
    }
    fs::write(path, serde_json::to_string_pretty(&doc)?)?;
    Ok(format!(
        "Removed AdaptiveMind hooks from {} (backup: {})",
        path.display(),
        bak.display()
    ))
}

fn write_json_with_backup(path: &Path, value: &serde_json::Value, dry_run: bool) -> Result<String> {
    if dry_run {
        return Ok(format!("[dry-run] Would write {}", path.display()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        let _ = backup_file(path)?;
    }
    fs::write(path, serde_json::to_string_pretty(value)?)?;
    Ok(format!(
        "Wrote {} (backup created if pre-existing)",
        path.display()
    ))
}
