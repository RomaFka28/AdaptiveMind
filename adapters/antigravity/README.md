# AdaptiveMind — Antigravity Adapter

AdaptiveMind integrates with Antigravity as a local STDIO MCP server exposing 8 consolidated tools (`am_context`, `am_observe`, `am_memory`, `am_world`, `am_skill`, `am_learn`, `am_verify`, `am_stats`).

Generate the snippet cleanly without modifying global settings:

```bash
adaptivemind install --target antigravity --scope project --yes
```

This writes `.antigravity/adaptivemind-mcp.json` (creating a timestamped backup if it already exists). Add the `adaptivemind` entry to your Antigravity MCP config when ready.
