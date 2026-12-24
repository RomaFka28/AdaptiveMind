# AdaptiveMind — Architecture (`ARCHITECTURE.md`)

## 1. High-Level Design

AdaptiveMind uses a **4-crate Rust workspace** to keep compilation fast, dependency graphs clean, and module boundaries cohesive—avoiding unnecessary 13-crate fragmentation while keeping every engine cleanly separated and extensible.

```text
AdaptiveMind/
├── crates/
│   ├── adaptivemind-core/      # Domain, Security, Storage/Migrations, World Model, Observation,
│   │                           # Memory, Learning, Retrieval, Skills, Validation, Consolidation, Benchmark
│   ├── adaptivemind-providers/ # LlmProvider & EmbeddingProvider traits (NoOp, LocalHash, Ollama, OpenAI-compat)
│   ├── adaptivemind-mcp/       # Official rmcp STDIO MCP server (8 consolidated tools)
│   └── adaptivemind-cli/       # `adaptivemind` binary (18 CLI commands + hook-ingest)
├── adapters/
│   ├── codex/                  # Codex CLI/Desktop templates, AGENTS snippet, SKILL.md
│   └── opencode/               # OpenCode TypeScript plugin (`tool.execute.*`, `event`)
├── migrations/
│   └── 0001_initial.sql        # Embedded versioned SQLite + FTS5 schema
└── docs/                       # Research, Competitors, Feasibility, Architecture, Roadmap, Threat Model
```

### Engine Interactions

```mermaid
flowchart TD
    A["AI Agent (Codex / OpenCode / Any MCP Client)"] -->|STDIO JSON-RPC| M["adaptivemind-mcp (8 tools)"]
    A -->|Lifecycle Hooks| C["adaptivemind-cli (hook-ingest)"]
    M --> Core["adaptivemind-core"]
    C --> Core
    subgraph CoreEngines ["adaptivemind-core Engines"]
        OBS["Observation Engine"] --> LRN["Continual Learning Engine"]
        LRN --> MEM["Memory Engine (6 types)"]
        LRN --> WM["World Model Engine (Graph + Transitions)"]
        LRN --> SKL["Skill Engine (Lifecycle)"]
        VAL["Validation Engine (Hashes/Git/Checks)"] --> WM
        VAL --> MEM
        CON["Consolidation Engine (Dedup/Archive)"] --> MEM
        RET["Retrieval Engine (FTS5 + Graph + Vec)"] --> MEM
        RET --> WM
        RET --> SKL
        SEC["Security Guard (Redact/Frame/Path/Cmd)"]
    end
    Core --> DB[("SQLite + WAL + FTS5")]
    Core --> Prov["adaptivemind-providers (NoOp / LocalHash / Optional LLM)"]
```

---

## 2. Six Memory Types & Epistemic Lifecycle

| Type | Purpose | Typical Source |
| :--- | :--- | :--- |
| `episodic` | Session events, task summaries, command traces & outcomes | Observation Engine |
| `semantic` | Verified facts, project conventions, architectural invariants | Learning Engine / User / Agent |
| `procedural` | Tested step-by-step workflows and tool recipes | Learning Engine / Skill Engine |
| `working` | Short-lived, token-bounded active task state | Current session (`expires_at`) |
| `negative` | Known failing approaches + exact conditions where they fail | Failed command/test observations |
| `environmental` | OS, shell, installed toolchains, project root metadata | Workspace scanner / `doctor` |

**Epistemic status ladder**:
`observation` → `hypothesis` → `verified` | `refuted` | `stale` | `archived`

Every memory records:
- `project_id` (`NULL` for global knowledge, project UUID for isolated knowledge)
- `provenance_json` (origin source, session/observation IDs, verification method)
- `confidence` (`0.0..=1.0`)
- `success_count` / `failure_count`
- `token_estimate`
- `knowledge_versions` snapshot on every mutation (enables rollback)

---

## 3. Symbolic World Model

Instead of flat text notes, the World Model stores a typed state-transition graph:
- **`world_entities`**: `project`, `file`, `module`, `symbol`, `dependency`, `command`, `tool`, `config`, `constraint`, `issue`, `solution`, each with `canonical_key`, `state_json`, `file_path`, `content_hash` (BLAKE3), `git_rev`, `confidence`, and `status`.
- **`world_relations`**: Directed typed edges (`depends_on`, `contains`, `defines`, `fixes`, `conflicts_with`, `uses_tool`, `verified_by`, etc.).
- **`world_transitions`**: `(entity_id, action)` with `preconditions_json`, `expected_outcome_json`, `observed_outcome_json`, `success_count`, `failure_count`, and `last_verified_at`.

Incremental scanning compares BLAKE3 content hashes so unchanged files are skipped on subsequent runs.

---

## 4. Skill Engine Lifecycle

`candidate → validation → approved → active → deprecated → archived`

- Skills store version, scope, inputs, preconditions, required permissions, declarative steps, expected result, verification rule, limitations, source experience IDs, invalidation rules, and success/failure counters.
- **Safety gate**: Automatic execution of arbitrary shell commands is denied. Skills declare structured steps and explicit permission scopes; elevated permissions require explicit approval.

---

## 5. MCP Server: 8 Consolidated Tools

Rather than registering 21 separate schemas (which bloat every LLM turn's system prompt), AdaptiveMind consolidates into **8 orthogonal, action-dispatched tools**:

| Tool | Actions / Responsibility |
| :--- | :--- |
| `am_context` | Session start/end & token-budgeted context preparation |
| `am_observe` | Record tool calls, commands, exit codes, diffs, test results, errors, token stats |
| `am_memory` | Search, get, record, invalidate, or rollback memories across all 6 types |
| `am_world` | Query entities/relations/transitions, update state, or run incremental workspace scan |
| `am_skill` | Search, get, propose, validate, transition lifecycle, or dry-run/record skill outcome |
| `am_learn` | Run continual learning cycle & consolidation on a session or project |
| `am_verify` | Validate file hashes, git rev drift, stale memories, and preconditions |
| `am_stats` | Retrieve memory, world-model, skill, session, and token/latency metrics |

---

## 6. Architectural Decision Records (ADR Log)

- **ADR-001 (4-crate workspace)**: Keeps compile times and cognitive overhead low while cleanly separating core engines, optional providers, MCP transport, and CLI.
- **ADR-002 (SQLite + WAL + FTS5)**: Single-file local persistence with ACID guarantees, zero daemon, fast BM25 full-text search, and straightforward `VACUUM INTO` backups.
- **ADR-003 (8 consolidated MCP tools)**: Cuts static MCP tool-schema token overhead by more than half compared to 21 fine-grained tools while preserving full capability.
- **ADR-004 (Deterministic learning default)**: Guarantees zero extra LLM token cost, full offline usability, and reproducible tests; optional LLM providers plug in through `LlmProvider`.
- **ADR-005 (Dual license MIT OR Apache-2.0)**: Matches standard Rust crate ecosystem licensing and maximizes downstream compatibility.
