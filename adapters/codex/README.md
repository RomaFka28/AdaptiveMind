# AdaptiveMind — OpenAI Codex Adapter

## Compatibility Matrix

| Surface | MCP (`config.toml`) | `AGENTS.md` | Skills (`SKILL.md`) | Hooks (`hooks.json`) |
| :--- | :--- | :--- | :--- | :--- |
| **Codex CLI / TUI** | Supported | Supported | Supported | Supported (requires `/hooks` trust approval) |
| **Codex Desktop** | Shared `~/.codex/config.toml` | Shared | Shared | Shared engine; GUI PATH/env vars may require absolute binary path |

## Safe Installation

Preview changes first:
```bash
adaptivemind install --target codex --scope project --dry-run
```

Apply (always creates timestamped `.bak.*` backups of existing files):
```bash
adaptivemind install --target codex --scope project --yes
```

In Codex TUI, review and approve newly added hooks with `/hooks`.

## Fallback Mode
If hooks are disabled or untrusted, Codex continues to use AdaptiveMind via the STDIO MCP server (`adaptivemind mcp`).
