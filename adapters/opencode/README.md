# AdaptiveMind — OpenCode Adapter

This TypeScript plugin integrates AdaptiveMind with OpenCode using its documented plugin hook system (`tool.execute.before`, `tool.execute.after`, `event`) and MCP server config (`opencode.json`).

## Installation

Preview changes:
```bash
adaptivemind install --target opencode --scope project --dry-run
```

Apply (creates timestamped backup if `opencode.json` already exists):
```bash
adaptivemind install --target opencode --scope project --yes
```

Copy or reference `adapters/opencode/src/index.ts` in `.opencode/plugins/` (project) or `~/.config/opencode/plugins/` (global).

## Loop Prevention
Every spawned `adaptivemind hook-ingest` call sets `ADAPTIVEMIND_HOOK_ACTIVE=1` and exits cleanly so it never breaks OpenCode sessions.
