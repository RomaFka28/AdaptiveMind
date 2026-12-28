# AdaptiveMind

[![CI](https://github.com/RomaFka28/AdaptiveMind/actions/workflows/ci.yml/badge.svg)](https://github.com/RomaFka28/AdaptiveMind/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/RomaFka28/AdaptiveMind)](https://github.com/RomaFka28/AdaptiveMind/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)

**Learn continuously. Think efficiently. Adapt intelligently.**

AdaptiveMind is a local, LLM-vendor-independent continual learning and symbolic world-modeling infrastructure for AI coding agents. It enables agents to accumulate verified experience, maintain a symbolic world model of each workspace, predict pitfalls before running commands, validate reusable declarative skills, detect stale knowledge automatically, and measure its own efficiency—**without modifying model weights** or requiring a cloud service.

> **Disclaimer**: AdaptiveMind is an independent open-source project inspired in part by *"Continual Learning is World Modeling"* (NeoCognition) and classic agent-memory literature (Voyager, Reflexion, ExpeL, Generative Agents, A-MEM). It is **not** an official implementation of NeoCognition or ApprenticeBench.

---

## Why AdaptiveMind?

Most AI coding agents start every session with amnesia: they re-discover the same build flags, repeat the same OS/shell mistakes, and dump sprawling Markdown notes into context until token budgets explode.

| Dimension | Flat Memory / Notes | AdaptiveMind |
| :--- | :--- | :--- |
| Representation | Append-only prose | 6 typed memories + symbolic entity/relation/transition graph |
| Learning cost | Often requires LLM calls per write | **100% deterministic zero-LLM baseline** (optional LLM providers) |
| Failures & Prediction | Easily forgotten or blurred | First-class **Negative Memory** + preflight `am_world(action="predict")` |
| Verification Gates | Repeatedly rediscovered | Automatic `reward_criteria` extraction from `AGENTS.md` & CI workflows |
| Skills & Reliability | Unstructured text snippets | Declarative skills with `exception_handlers`, `postconditions`, `pass^k`, `skill_ratio` |
| Search | Punctuation-blind full text | Hybrid FTS5 + escaped `LIKE` symbol/operator lookup (`&&`, `--all-targets`, `->`) + embeddings |
| Multi-project | Separate servers per repo | Single MCP server with `--global-db` and per-call `workspace_path` isolation |
| Safety | Raw text injected into prompts | Secret redaction, `<untrusted_memory_data>` framing, symlink-safe scanning, permission gates |

---

## Architecture

AdaptiveMind uses a minimal, extensible **4-crate Rust workspace** backed by embedded **SQLite (WAL + `synchronous=NORMAL` + FTS5)**:

- **`adaptivemind-core`**: Domain types, security guards, SQLite storage & versioned migrations (`0001_initial.sql`, `0002_swm_upgrade.sql`), retention/project cleanup (`prune_old_data`, `delete_project`, `vacuum`), Observation Engine, 6-type Memory Engine (`episodic`, `semantic`, `procedural`, `working`, `negative`, `environmental`) with Unicode/Cyrillic case-folding, Symbolic World Model Engine (entities, relations, action-aligned transitions, `predict_action`, `extract_reward_criteria`, batched transactional BLAKE3 scanner with symlink/junction cycle guards and ghost-file `removed` tracking), Deterministic Continual Learning Engine, Skill Engine (`candidate → validation → approved → active → deprecated → archived`, `exception_handlers`, `postconditions`, `pass^k`, `approve_and_activate`), Validation Engine, Compressive Consolidation Engine (`episodes_compressed`), Symbol/Operator-aware Hybrid Retrieval Engine, and A/B/C/D Benchmark Engine.
- **`adaptivemind-providers`**: `LlmProvider` and `EmbeddingProvider` traits (`NoOpLlmProvider` & zero-download `LocalHashEmbeddingProvider` by default; optional opt-in `OllamaProvider`, `OpenAiCompatibleProvider`, and `local-onnx` feature placeholder).
- **`adaptivemind-mcp`**: Official `rmcp` (`3.17.0`) STDIO MCP server exposing **8 consolidated, token-efficient tools**: `am_context`, `am_observe`, `am_memory`, `am_world`, `am_skill`, `am_learn`, `am_verify`, `am_stats` — all supporting optional `workspace_path` for multi-project switching from a single server process. All tracing goes strictly to `stderr`.
- **`adaptivemind-cli`**: Single `adaptivemind` binary with `init`, `install`, `uninstall`, `doctor`, `status`, `mcp`, `stats`, `learn`, `search`, `skills` (incl. `approve`), `verify`, `benchmark`, `export`, `import`, `backup`, `restore`, `reset --project-only`, `prune --vacuum`, `projects`, `config`, and `hook-ingest`. Global flags `--global-db` and `--db-path` work across commands.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for diagrams and ADRs, and [docs/RESEARCH.md](docs/RESEARCH.md) for cited papers.

---

## Quick Start

### 1-Command Install (No Rust Required)

The installers verify the release archive with SHA-256, install the binary and configure **Codex and Antigravity** for the current user. No Rust toolchain is required.

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.ps1 | iex
```

**macOS / Linux:**

```bash
curl -fsSL https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.sh | bash
```

Restart both clients, review MCP permissions and approve Codex hooks via `/hooks` if prompted. Run `adaptivemind check-mcp` to verify startup and tool discovery. On Linux and macOS add `~/.local/bin` to PATH if needed.

Both clients use the absolute binary path and `mcp --global-db`. Pass the active project's absolute `workspace_path`. The shared database is `~/.adaptivemind/adaptivemind.db`. Local databases are not migrated. Project settings may override global settings.

Codex gets an MCP entry, hooks and a skill under `~/.agents/skills/adaptivemind`. The Antigravity plugin goes into `~/.gemini/config/plugins/adaptivemind`. If `~/.gemini/config/mcp_config.json` already defines AdaptiveMind, the installer updates that entry without duplicating it. Existing configuration files are backed up before changes.

Saved script flags include `-SkipCodex` / `--skip-codex`, `-SkipPlugin` / `--skip-plugin` and `-OpenCode` / `--opencode`.

### Build from source

```bash
cargo build --release
```

### Initialize a workspace

```bash
adaptivemind init
adaptivemind doctor
adaptivemind status
```

### Run the MCP server (STDIO)

Single project:

```bash
adaptivemind mcp --workspace .
```

Unified multi-project database (isolated by `workspace_path` / `project_id`, shared `scope = "global"` layer):

```bash
adaptivemind mcp --workspace . --global-db
```

### Common CLI workflows

```bash
adaptivemind search "cargo fmt && cargo test" --max-tokens 600
adaptivemind learn --consolidate
adaptivemind verify
adaptivemind skills list
adaptivemind skills approve <skill-id>
adaptivemind stats --global-db
adaptivemind projects --global-db
adaptivemind prune --global-db --days 180 --vacuum
adaptivemind reset --global-db --project-only --yes
adaptivemind benchmark --json
adaptivemind backup --out backup.db
adaptivemind export --out memories.json
```

All commands support `--json` for machine-readable output. Destructive/mutating commands (`install`, `uninstall`, `restore`, `reset`, `projects --delete`, `projects --prune-missing`) require `--yes` (and `install` supports `--dry-run`).

---

## Agent Integrations

### OpenAI Codex (CLI & Desktop)

Preview and apply configuration safely (timestamped `.bak.*` backups are always created for existing files):

```bash
adaptivemind install --target codex --scope project --dry-run
adaptivemind install --target codex --scope project --yes
```

Templates live in [adapters/codex/](adapters/codex/), including a Codex CLI vs. Desktop compatibility matrix and deep `hooks.json` merge (`PostToolUse`, `PostToolUseFailure`, `Stop`). In Codex TUI, review and trust new hooks with `/hooks`.

### OpenCode

```bash
adaptivemind install --target opencode --scope project --dry-run
adaptivemind install --target opencode --scope project --yes
```

The TypeScript plugin adapter lives in [adapters/opencode/src/index.ts](adapters/opencode/src/index.ts) and forwards events to `adaptivemind hook-ingest` with loop prevention (`ADAPTIVEMIND_HOOK_ACTIVE=1`).

### Antigravity

Ready-to-use MCP config and `always_on` continual learning workflow rule live in [adapters/antigravity/](adapters/antigravity/):
- [adapters/antigravity/mcp.json.template](adapters/antigravity/mcp.json.template)
- [adapters/antigravity/adaptivemind-rule.md](adapters/antigravity/adaptivemind-rule.md)

---

## Security Model

AdaptiveMind treats all persisted memories, tool outputs, and files as **untrusted data**:
- **Secret redaction** (OpenAI/Anthropic/GitHub/AWS/JWT/Bearer/private keys/generic key-value credentials) before SQLite persistence and before context output.
- **Prompt-injection boundary framing**: retrieved content is wrapped in `<untrusted_memory_data ...>...</untrusted_memory_data>` with `injection_warning="true"` on suspicious patterns.
- **Project isolation**: queries scope strictly to `project_id` unless explicitly marked `scope = "global"`.
- **Filesystem & command safety**: path-traversal guards, symlink/NTFS junction cycle protection, UTF-8 char-boundary safety, command-injection guards, SQL quote escaping in `VACUUM INTO`, and skill permission validation (`sudo`, `sandbox:bypass`, `shell:unrestricted`, and unapproved shell execution are rejected).
- **Zero telemetry & zero default network calls**: external LLM APIs are disabled unless explicitly configured.

See [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) and [SECURITY.md](SECURITY.md).

---

## Benchmark Results (Measured)

### Comparative A/B/C/D Harness

Output from `target/release/adaptivemind.exe benchmark --json` on Windows 11 x86_64 (Rust `1.100.1`, release build):

| Mode | Avg Context Tokens | Learning Tokens | Avg Retrieval Latency (µs) | Modeled Repeated Errors | Modeled Tool Calls |
| :--- | ---: | ---: | ---: | ---: | ---: |
| A: Baseline (no memory) | 0.0 | 0 | 0.0 | 3 | 30 |
| B: Flat persistent memory (full dump) | 228.0 | 0 | 5.0 | 1 | 20 |
| C: AdaptiveMind Memory Engine (hybrid + budgeted) | 129.4 | 0 | 1181.4 | 0 | 15 |
| D: Full AdaptiveMind (World Model + Learning + Skills) | 129.0 | 0 | 692.6 | 0 | 10 |

> **Honest Methodology Note**: This benchmark runs deterministically in an isolated in-memory SQLite database with **no live LLM calls**. `avg_context_tokens`, `learning_tokens`, and `avg_retrieval_latency_us` are measured directly on the host machine; `estimated_repeated_errors` and `estimated_tool_calls` are modeled from actual retrieval hit/miss outcomes on the 5-task transfer suite.

### Criterion Micro-Benchmarks (Measured)

From `cargo bench -p adaptivemind-core --bench core_bench` (release profile, Windows 11 x86_64):

| Benchmark | Median | Confidence Interval |
| :--- | ---: | :--- |
| `hybrid_retrieval_200_records` | **2.31 ms** | `[2.28 ms .. 2.35 ms]` |
| `hybrid_retrieval_1000_records` | **4.45 ms** | `[4.43 ms .. 4.48 ms]` |
| `hybrid_retrieval_10000_records` | **18.44 ms** | `[17.88 ms .. 19.06 ms]` |
| `symbol_retrieval_10000_records` (`"&&"`) | **16.87 ms** | `[16.72 ms .. 17.05 ms]` |

### Real-World Workspace Scan (Measured)

On a real multi-crate Rust repository (594 source files excluding `target`/`.git`/`dist`, 56 dependencies, 1,819 public symbols, 13 CI reward criteria):
- **Cold scan**: **562 ms**
- **Incremental rescan**: **265 ms** (594 unchanged, 0 rewritten)

---

## Known Limitations

1. **OpenCode Desktop/CLI (`opencode v0.0.0-dev-1608`) verified schema**: `adaptivemind install --target opencode` writes to `<workspace>/opencode.json` under `mcp.servers.adaptivemind` (matching `opencode-cli.exe mcp add`). In standalone smoke testing, `opencode-cli.exe mcp list --standalone` reported `No MCP servers configured` for project-local `opencode.json` in that dev build.
2. **Deterministic learning** captures command outcomes, error categories (`compile_error`, `test_failure`, `missing_binary`, `permission_denied`, `shell_syntax`, `runtime_error`), contradictions, single-step & 2-step workflow candidates, CI/AGENTS reward criteria, and Rust/TS/JS public symbols at **zero LLM token cost**.
3. **`local-onnx` feature** is reserved as an opt-in Cargo feature; default builds use zero-download local hash n-gram embeddings for fast offline startup.

---

## Documentation

- [docs/RESEARCH.md](docs/RESEARCH.md) — Continual learning & world modeling research summary
- [docs/COMPETITORS.md](docs/COMPETITORS.md) — Memory frameworks & complementary tools analysis
- [docs/FEASIBILITY.md](docs/FEASIBILITY.md) — Stack feasibility & Codex/OpenCode compatibility matrix
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Workspace architecture, schema, MCP design & ADRs
- [docs/ROADMAP.md](docs/ROADMAP.md) — Phases 0–9 roadmap
- [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) — Security threat model & mitigations
- [README.ru.md](README.ru.md) — Документация на русском языке

## License

Dual-licensed under [MIT OR Apache-2.0](LICENSE).
