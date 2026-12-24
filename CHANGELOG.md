# Changelog

All notable changes to AdaptiveMind are documented in this file.

## [0.1.0] - 2026-12-25

### Added
- **4-crate Rust workspace**: `adaptivemind-core`, `adaptivemind-providers`, `adaptivemind-mcp`, `adaptivemind-cli`.
- **Storage & Migrations**: SQLite with WAL mode (`PRAGMA synchronous = NORMAL`), foreign keys, FTS5 (`memories_fts`), embedded migrations (`migrations/0001_initial.sql`, `migrations/0002_swm_upgrade.sql`), `VACUUM INTO` backup with SQL quote escaping, restore, JSON export/import, audit log, knowledge version rollback, `prune_old_data`, `vacuum`, `delete_project`, and `prune_missing_projects`.
- **6-Type Memory Engine**: `episodic`, `semantic`, `procedural`, `working`, `negative`, `environmental` with strict project/global isolation, epistemic status ladder, and Unicode/Cyrillic case-insensitive normalization (`to_lowercase()`).
- **Symbolic World Model Engine**: entities, typed relations, state transitions, action-aligned `predict_action` (`SwmPrediction` with `pass^4`, `known_pitfalls`, `exception_hints`, `reward_criteria`, `matching_skills`), automatic `extract_reward_criteria` from `AGENTS.md` and `.github/workflows/*.{yml,yaml}`, batched transactional BLAKE3 scanning, deterministic public symbol extraction (Rust/TS/JS), symlink/NTFS junction cycle guards (`visited_dirs`), ghost-file cleanup (`status = 'removed'`), and UTF-8 char-boundary safety.
- **Observation & Deterministic Learning Engine**: BLAKE3 idempotency dedup, bounded queues, zero-LLM continual learning with error classification (`compile_error`, `test_failure`, `missing_binary`, `permission_denied`, `shell_syntax`, `runtime_error`), negative memory extraction (`dimension: "reason"`), contradiction detection, and single-command / 2-step `workflow-*` skill candidate mining.
- **Skill Engine**: lifecycle `candidate -> validation -> approved -> active -> deprecated -> archived`, declarative plans, strict permission checks, `exception_handlers`, `postconditions`, `pass_at_1` / `pass_pow_k`, `skill_runs_total` / `skill_ratio` metrics, and `approve_and_activate`.
- **Compressive Consolidation & Validation**: duplicate archival, stale archival, redundant episodic compression (`episodes_compressed`), file hash & `git HEAD` drift detection.
- **Symbol/Operator-Aware Hybrid Retrieval**: SQLite FTS5 BM25 + escaped `LIKE` symbol/operator lookup (`&&`, `||`, `->`, `::`, `--all-targets`, `-D`) + cosine embeddings + `world_transitions` hints + strict `max_tokens` budget + `<untrusted_memory_data>` framing.
- **Security**: secret redaction, prompt-injection detection and framing, path-traversal guard, command-injection guard, skill permission validator, and `ADAPTIVEMIND_HOOK_ACTIVE=1` hook loop guard.
- **Multi-Project MCP Server (`rmcp` STDIO)**: 8 consolidated tools (`am_context`, `am_observe`, `am_memory`, `am_world`, `am_skill`, `am_learn`, `am_verify`, `am_stats`) with optional `workspace_path` per call and `--global-db` / `--db-path` support. All tracing strictly targets `stderr`.
- **CLI & Adapters**: `adaptivemind` binary with `init`, `install`, `uninstall`, `doctor`, `status`, `mcp`, `stats`, `learn`, `search`, `skills` (including `approve`), `verify`, `benchmark`, `export`, `import`, `backup`, `restore`, `reset --project-only`, `prune --vacuum`, `projects`, `config`, and `hook-ingest`. Templates for Codex CLI/Desktop (deep `hooks.json` merge), OpenCode TypeScript plugin (`mcp.servers.adaptivemind`), and Antigravity (`adapters/antigravity/`).
- **Research & Architecture Docs**: `docs/RESEARCH.md`, `COMPETITORS.md`, `FEASIBILITY.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `THREAT_MODEL.md`, `SECURITY.md`, `README.md`, `README.ru.md`.
- **Tests & Benchmarks**: 31 passing tests (core, providers, E2E STDIO MCP, multi-project isolation, Unicode/Cyrillic, retention/vacuum, ghost files, property tests) and Criterion micro-benchmarks up to 10,000 records.
