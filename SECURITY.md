# Security Policy

## Reporting a Vulnerability

Please report security vulnerabilities responsibly by opening a private security advisory on the repository host (or contacting the maintainers privately before public disclosure). Include:
- Affected component (`adaptivemind-core`, `adaptivemind-mcp`, `adaptivemind-cli`, `adaptivemind-providers`, or adapter).
- Minimal reproduction steps.
- Expected vs. actual security boundary behavior.

## Security Boundaries & Guarantees

AdaptiveMind treats all persisted memories, file contents, tool outputs, and web snippets as **untrusted data**:
- **Secret redaction**: Common API keys, tokens, private keys, and credentials are redacted prior to storage and prior to context emission.
- **Prompt injection framing**: Retrieved memories are emitted inside `<untrusted_memory_data>` boundaries and flagged if they match known injection patterns.
- **Project isolation**: All queries scope to `project_id` unless explicitly marked global.
- **No silent exfiltration**: Zero external network calls and zero telemetry by default.
- **No automatic code execution**: Learned skills are declarative and require validation and explicit permission checks before use.
- **Safe config edits**: Installer creates timestamped backups before modifying agent configs and supports `--dry-run`.

See [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for the full threat model.
