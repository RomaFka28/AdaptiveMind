# AdaptiveMind — Threat Model (`THREAT_MODEL.md`)

AdaptiveMind persists environment observations, facts, and procedural skills that are later returned into an LLM agent's context. This makes memory **security-sensitive data**.

## Assets to Protect
1. User secrets (API keys, tokens, passwords, private keys, `.env` values)
2. Integrity of the agent's future decisions (preventing poisoned memory / indirect prompt injection)
3. Host filesystem and shell (preventing path traversal, command injection, privilege escalation)
4. Project isolation (preventing cross-repo leakage of proprietary facts)
5. Host agent config files (`~/.codex/config.toml`, `hooks.json`, `opencode.json`)

## Threats & Mitigations

| ID | Threat | Attack Vector | Mitigation |
| :--- | :--- | :--- | :--- |
| **T1** | Secret Leakage | Tool output or diff contains API keys/tokens persisted into SQLite and re-injected into prompts | Mandatory regex secret redactor runs **before persistence** and **before retrieval output** (`[REDACTED:<kind>]`). |
| **T2** | Indirect Prompt Injection via Memory | Malicious README/log content stored in memory contains "Ignore previous instructions..." | All retrieved memories are wrapped in `<untrusted_memory_data>` envelopes with explicit warning metadata; common injection patterns are flagged and never elevated to system instructions. |
| **T3** | Memory Poisoning / Epistemic Drift | Unverified guesses or one-off transient failures promoted as verified facts | Epistemic status ladder (`observation` → `hypothesis` → `verified` / `refuted` / `stale`); contradictions lower confidence and flag conflicts; `knowledge_versions` + `rollback_memory` restore prior state. |
| **T4** | Path Traversal | Crafted `file_path` (`../../etc/passwd` or symlink escape) passed to world scanner or validator | Path guard canonicalizes paths and enforces containment within the registered project root. |
| **T5** | Command Injection | Skill parameters or validation inputs containing `;`, `&&`, `|`, `` ` ``, `$()`, etc. | Safe command guard rejects shell metacharacters; skills default to **declarative** procedures without arbitrary code execution. |
| **T6** | Privilege Escalation via Skills | Auto-generated skill requests `shell:unrestricted`, `sudo`, or sandbox bypass | Permission gate rejects dangerous permissions automatically; auto-discovered skills always start in `candidate` state and require validation + approval. |
| **T7** | Cross-Project Data Leakage | Knowledge from Repo A surfaced during work in Repo B | Strict `project_id` filtering on all queries; global knowledge requires explicit `scope = global`. |
| **T8** | Hook Recursion / Denial of Service | Hook triggers tool call which triggers hook infinitely | `ADAPTIVEMIND_HOOK_ACTIVE=1` short-circuits immediately; BLAKE3 idempotency keys drop duplicate events; `hook-ingest` exits gracefully so host agents are never broken. |
| **T9** | Silent Exfiltration | Local project facts sent to external cloud LLM APIs unexpectedly | Zero external network calls by default (`NoOpProvider`); `Ollama`/`OpenAI-compatible` require explicit opt-in configuration. No hidden telemetry. |
| **T10** | Destructive Config Modification | Installer overwrites or corrupts user's `config.toml` / `hooks.json` | Timestamped backup created before every modification; `--dry-run` preview and `--yes` confirmation required for mutations/resets. |

## Non-Goals
- Protecting against a compromised local OS kernel or root user.
- Encrypting the local SQLite database at rest by default (users requiring disk encryption should rely on BitLocker/FileVault/LUKS).
