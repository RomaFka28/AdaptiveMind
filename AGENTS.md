# AdaptiveMind — Contributor & Agent Guidelines (`AGENTS.md`)

- **Workspace**: 4 Rust crates (`adaptivemind-core`, `adaptivemind-providers`, `adaptivemind-mcp`, `adaptivemind-cli`).
- **Build & verify**:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo build --release`
- **MCP STDIO rule**: Never write logs or banners to `stdout` in `adaptivemind mcp`; all tracing must target `std::io::stderr`.
- **Security rules**:
  - Never persist unredacted secrets into SQLite.
  - Never remove `<untrusted_memory_data>` framing from retrieved context.
  - Never execute arbitrary shell commands from learned skills without explicit validation and permissions.
  - Never modify user global configs (`~/.codex`, `~/.config/opencode`) in tests; always use `tempfile::TempDir`.
- **Honesty rule**: Never fabricate benchmark numbers or claim official affiliation with NeoCognition.
