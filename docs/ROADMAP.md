# AdaptiveMind — Roadmap (`ROADMAP.md`)

| Phase | Milestone | Key Deliverables | Exit Criteria |
| :--- | :--- | :--- | :--- |
| **Phase 0** | Research & Architecture | `RESEARCH.md`, `COMPETITORS.md`, `FEASIBILITY.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `THREAT_MODEL.md` | All docs written with verified sources & clear hypotheses |
| **Phase 1** | Foundation | 4-crate Rust workspace, SQLite + WAL + FTS5, migrations, config, security guards, CLI skeleton | Clean build + migration & security tests passing |
| **Phase 2** | Persistent Memory | 6 memory types, project/global isolation, provenance, versioning, rollback, FTS5 search | CRUD, isolation, rollback, and dedup tests passing |
| **Phase 3** | Agent Integration | 8-tool `rmcp` STDIO MCP server, 18 CLI commands, `hook-ingest`, Codex & OpenCode adapters | Live STDIO MCP protocol test + TempDir installer/backup tests |
| **Phase 4** | Symbolic World Model | Entities, relations, state transitions, incremental BLAKE3 workspace scanner, git rev tracking | World-model CRUD, graph traversal & incremental scan tests |
| **Phase 5** | Continual Learning | Deterministic learning pipeline, negative memory extraction, contradiction detection, consolidation | End-to-end session → learn → consolidate → retrieve tests |
| **Phase 6** | Skill Acquisition | Candidate skill mining from repeated successes, lifecycle state machine, permission checks | Lifecycle, invalidation & safety-denial tests |
| **Phase 7** | Advanced Retrieval | Hybrid ranking (FTS5 + identifier + graph + cosine embedding), token budget cap, untrusted framing | Retrieval relevance & strict token-budget proptest |
| **Phase 8** | Benchmarking | A/B/C/D comparative benchmark harness + Criterion micro-benchmarks | Real measured outputs recorded honestly in README |
| **Phase 9** | Production Release | CI matrix (Windows/macOS/Linux), English & Russian READMEs, `SECURITY.md`, `CHANGELOG.md` | `fmt`, `clippy -D warnings`, `test`, `build --release` green |
