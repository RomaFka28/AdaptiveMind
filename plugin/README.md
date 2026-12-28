# AdaptiveMind Plugin

Bundles the `adaptivemind` STDIO MCP server (`--global-db`), the `always_on` SWM continual-learning workflow rule, and the `adaptivemind` skill as a single toggleable plugin.

## Quick Install

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.ps1 | iex
```

### macOS / Linux

```bash
curl -fsSL https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.sh | bash
```

The installers verify the release archive with SHA-256, install the binary and configure **Codex and Antigravity** for the current user. No Rust toolchain is required.

## What's Inside

- `plugin.json` — plugin manifest (`adaptivemind`, `v0.1.1`)
- `mcp_config.json` — STDIO MCP server (`adaptivemind mcp --global-db`)
- `rules/AGENTS.md` — concise SWM continual-learning workflow rule
- `skills/adaptivemind/SKILL.md` — tool & maintenance reference skill
- `assets/logo.svg` — plugin icon
