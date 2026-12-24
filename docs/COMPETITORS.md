# AdaptiveMind — Ecosystem & Competitor Analysis (`COMPETITORS.md`)

> Licenses and architectural details below reflect publicly documented project information verified during research. Vendor benchmark claims (e.g., LongMemEval, LoCoMo) vary substantially by harness, judge model, and ingestion cost; AdaptiveMind does not rely on unverified vendor leaderboard claims.

## 1. Agent Memory Frameworks

| Project | License | Core Architecture | Primary Write Path | Key Strengths | Limitations for Local Coding Agents |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Letta** (formerly MemGPT) | Apache-2.0 | OS-style hierarchical virtual context (core/archival memory blocks) | Agent explicitly self-edits memory via tools | Strong autonomous memory paging; stateful agent runtime | Full agent runtime/server model; heavier than a sidecar MCP tool |
| **Mem0** | Apache-2.0 | Vector store + LLM-extracted atomic facts | Conversation → LLM fact extraction → vector/KV store | Drop-in preference & chat memory API | High write-time LLM token cost; weak symbolic code/environment grounding |
| **Zep / Graphiti** | Apache-2.0 (core) | Bi-temporal knowledge graph (valid-at / recorded-at windows) | Stream → LLM graph extraction → graph + hybrid search | Excellent temporal reasoning for changing enterprise facts | Python-centric stack; write-time LLM overhead; not focused on local CLI skills |
| **Cognee** | Apache-2.0 | Graph + vector knowledge layer over documents and code | Docs/code/chat → LLM parsing → graph + vector store | Multi-source document/code ingestion | Heavy ingestion pipeline; external/local LLM generally expected |
| **A-MEM** | Research (`arXiv:2502.12110`) | Zettelkasten dynamic associative memory notes | LLM-assisted note enrichment and dynamic cross-linking | Flexible evolving memory graph | Research prototype; lacks built-in security/secret redaction/MCP runtime |

### Where AdaptiveMind Differs
1. **Local-first, zero-daemon Rust binary**: Single compiled executable with embedded SQLite + FTS5; no Docker, Neo4j, Qdrant, or mandatory Python server.
2. **Deterministic learning baseline**: Learns from exit codes, tool outcomes, file hashes, and repeated sequences with **zero** mandatory LLM tokens during ingestion.
3. **Symbolic World Model for dev environments**: Models entities, relations, states, preconditions, and expected vs. observed transitions—not just conversational facts.
4. **First-class Negative Memory**: Explicitly records failed attempts and conditions so agents stop repeating known dead ends.
5. **Security-first memory**: Built-in secret redaction, untrusted-data framing, path-traversal/command-injection guards, permission-checked declarative skills, audit log, and rollback.

---

## 2. Complementary Coding-Agent Tools (Non-Duplication Analysis)

AdaptiveMind is designed to **complement**, never require or unnecessarily replace, existing developer-agent tools:

| Tool | Role | Potential Overlap with AdaptiveMind | Integration & Non-Duplication Strategy |
| :--- | :--- | :--- | :--- |
| **Serena MCP** | Semantic LSP/AST code navigation, symbol definitions & references | File/symbol discovery | AdaptiveMind stores *high-level symbolic facts, relations, and learned lessons*, not a full LSP server. Let Serena handle live AST queries. |
| **Context Mode MCP** | Context compression, log indexing, sandboxed filtering | Context budget management | AdaptiveMind compresses *cross-session experience and memories*; Context Mode compresses *within-session large outputs*. |
| **RTK** | Token-efficient CLI proxy for noisy `git`/build/test outputs | Output token reduction | Orthogonally complementary: RTK trims raw stdout; AdaptiveMind remembers which commands/patterns work or fail across sessions. |
| **Superpowers** | Engineering methodology skills (TDD, debugging, verification, planning) | Skill/procedure files | Superpowers provides curated human-authored methodologies; AdaptiveMind acquires *project-specific, empirically validated* procedural skills. |
| **Context7** | Live external library/framework documentation lookup | Documentation retrieval | AdaptiveMind stores *local project knowledge & outcomes*, never external web docs cache. |
| **CodeMode** | Batched code/tool orchestration | Tool call reduction | AdaptiveMind's compact 8-tool MCP surface pairs cleanly with batched tool execution. |

### Conflict & Loop Prevention Rules
- Hooks invoked by AdaptiveMind set `ADAPTIVEMIND_HOOK_ACTIVE=1` so recursive hook triggers are ignored immediately.
- Observation ingestion uses a deterministic **BLAKE3 idempotency key** over `(session_id, kind, tool_name, command, exit_code, payload_hash)` to suppress duplicate events when both MCP calls and client hooks report the same action.
- AdaptiveMind never wraps, intercepts, or modifies the config of Serena, RTK, Context Mode, Superpowers, Context7, or CodeMode.
