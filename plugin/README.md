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

Both installers download the prebuilt `adaptivemind` binary from GitHub Releases (no Rust toolchain required), add it to `PATH`, and install this plugin bundle into Antigravity's plugins directory if present.

## What's Inside

- `plugin.json` — plugin manifest (`adaptivemind`, `v0.1.0`)
- `mcp_config.json` — STDIO MCP server (`adaptivemind mcp --global-db`)
- `rules/AGENTS.md` — concise SWM continual-learning workflow rule
- `skills/adaptivemind/SKILL.md` — tool & maintenance reference skill
- `assets/logo.svg` — plugin icon
