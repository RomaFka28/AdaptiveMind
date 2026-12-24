# AdaptiveMind — Feasibility & Platform Compatibility (`FEASIBILITY.md`)

## 1. Hardware Targets & Resource Profile

AdaptiveMind is engineered to run comfortably alongside coding agents on:
- **Windows 11 x86_64** (e.g., 16 GB RAM, RTX 2060 or CPU-only)
- **macOS on Apple Silicon** (arm64, unified memory)
- **Linux x86_64 / arm64**

Because the default runtime uses:
- Compiled Rust binary + SQLite (WAL + FTS5)
- Zero mandatory background LLM process
- Deterministic zero-download local hash n-gram embeddings (optional `fastembed` ONNX feature kept opt-in)

Target steady-state footprint is minimal (tens of MB RSS, sub-10ms typical FTS5/hybrid retrieval latency on thousands of records). Exact measured numbers on this machine are reported in `README.md` after Phase 8 benchmarks.

---

## 2. Technology Stack Evaluation

| Component | Choice | Rationale | Trade-offs |
| :--- | :--- | :--- | :--- |
| Core language | Rust (stable, edition 2021) | Memory safety, single native binary, low RSS, fast startup | Longer initial compile time |
| Async runtime | `tokio` | Required by `rmcp` and async I/O | Minor binary size overhead |
| Storage | `rusqlite` (`bundled`, `fts5`) | Zero external DB daemon; reliable ACID; fast BM25 full-text search | Single-writer concurrency (fine for local sidecar with WAL) |
| MCP SDK | `rmcp` (official Rust MCP SDK) | Standards-compliant STDIO MCP server with typed schemas | API evolves fast across major versions; pinned in `Cargo.toml` |
| Hashing | `blake3` | Fast cryptographic hashing for file drift detection and event dedup | None significant |
| CLI | `clap` (derive) | Robust flags, subcommands, shell help, JSON mode | None significant |
| Embeddings | Built-in local hash n-gram (default) + optional `fastembed` (opt-in feature) | Zero auto-downloads, works offline on any OS | Hash embeddings are lexical/subword, not deep semantic unless ONNX feature is enabled |
| Optional LLM | `LlmProvider` trait (`NoOp`, `Ollama`, `OpenAI-compatible`) | Vendor-independent, disabled by default | Optional HTTP calls require explicit user config |
| OpenCode adapter | TypeScript (`@opencode/plugin` contract) | Native match for OpenCode's plugin system | Requires Node/Bun when OpenCode loads plugins |

---

## 3. Codex CLI vs. Codex Desktop Compatibility Matrix

Based on publicly documented OpenAI Codex configuration surfaces (`config.toml`, `hooks.json`, `AGENTS.md`, `.agents/skills/*/SKILL.md`). *Note: neither `codex` nor `opencode` is installed in the current build machine, so integration is verified via schema templates, fixture payloads, and isolated `TempDir` installer tests rather than live host execution.*

| Capability | Codex CLI / TUI | Codex Desktop | Status in AdaptiveMind |
| :--- | :--- | :--- | :--- |
| STDIO MCP server via `config.toml` (`[mcp_servers.adaptivemind]`) | Confirmed supported | Confirmed shared config (`~/.codex/config.toml`) | Implemented (`adaptivemind mcp` + template) |
| Persistent instructions via `AGENTS.md` | Confirmed supported | Confirmed shared hierarchy | Implemented (`AGENTS.snippet.md`) |
| Progressive-disclosure Skills (`.agents/skills/<name>/SKILL.md`) | Confirmed supported | Confirmed shared format | Implemented (`adapters/codex/SKILL.md`) |
| Lifecycle hooks via `hooks.json` (`SessionStart`, `PreToolUse`, `PostToolUse`, `Stop`) | Confirmed supported; **requires explicit user trust approval (`/hooks`)** | Shared core engine; PATH/env vars may differ in GUI wrapper | Implemented (`hooks.json.template` + `hook-ingest` with loop guard & graceful exit 0) |
| Internal hidden reasoning / chain-of-thought | Not exposed | Not exposed | **Explicitly NOT attempted** |
| Token usage telemetry from host | Partial / varies by version & hook payload | Partial / varies by version | Optional fields in `hook-ingest` & `am_observe`; never fabricated |

**Fallback strategy**: If hooks are disabled, untrusted, or behave differently in Desktop GUI environments, Codex continues to use AdaptiveMind seamlessly via the STDIO MCP server (`am_context`, `am_observe`, `am_memory`, `am_world`, `am_skill`, `am_learn`, `am_verify`, `am_stats`).

---

## 4. OpenCode Compatibility Matrix

Based on publicly documented OpenCode TypeScript plugin architecture (`.opencode/plugins/` or `~/.config/opencode/plugins/`, `opencode.json`).

| Capability | OpenCode Support | Status in AdaptiveMind |
| :--- | :--- | :--- |
| MCP server in `opencode.json` | Confirmed supported | Documented template & installer support |
| Plugin hooks (`tool.execute.before`, `tool.execute.after`) | Confirmed supported | Implemented in `adapters/opencode/src/index.ts` |
| Lifecycle event subscriptions (`event`) | Confirmed supported | Implemented in `adapters/opencode/src/index.ts` |
| Loop prevention (`ADAPTIVEMIND_HOOK_ACTIVE=1`) | Supported via process env | Implemented in plugin and `hook-ingest` |
| Core engine coupling | None (communicates via CLI/MCP) | Rust core remains completely agent-agnostic |

---

## 5. Known Limitations

1. **No live Codex/OpenCode binaries on this dev host**: Adapter end-to-end tests validate config generation, backup/restore, idempotency, hook payload parsing, and loop guards against fixtures—live interactive host verification must be run by users with Codex/OpenCode installed.
2. **Deterministic learning limits**: Rule-based extraction reliably captures command outcomes, failure conditions, repeated tool sequences, and workspace drift, but nuanced architectural insights benefit from an optional user-configured LLM provider (`Ollama` or OpenAI-compatible API).
3. **Cross-platform builds**: Currently compiled and tested on Windows 11 x86_64; GitHub Actions CI matrix covers Ubuntu Linux, macOS Apple Silicon, and Windows.
