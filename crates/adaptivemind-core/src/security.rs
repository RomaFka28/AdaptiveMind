use regex::Regex;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use crate::error::{AdaptiveMindError, Result};

struct SecretRule {
    label: &'static str,
    regex: Regex,
}

fn secret_rules() -> &'static Vec<SecretRule> {
    static RULES: OnceLock<Vec<SecretRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let specs: &[(&str, &str)] = &[
            ("openai_key", r"\bsk-[A-Za-z0-9_-]{20,}\b"),
            ("anthropic_key", r"\bsk-ant-[A-Za-z0-9_-]{20,}\b"),
            ("github_token", r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b"),
            ("aws_access_key", r"\bAKIA[0-9A-Z]{16}\b"),
            (
                "jwt",
                r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
            ),
            (
                "bearer_token",
                r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]{16,}=*",
            ),
            (
                "private_key_block",
                r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?-----END [A-Z ]*PRIVATE KEY-----",
            ),
            (
                "generic_kv_secret",
                r#"(?i)\b(api[_-]?key|secret|password|passwd|access[_-]?token|auth[_-]?token)\s*([:=])\s*["']?([^\s"';,]{6,})["']?"#,
            ),
        ];
        specs
            .iter()
            .map(|(label, pat)| SecretRule {
                label,
                regex: Regex::new(pat).expect("valid static secret regex"),
            })
            .collect()
    })
}

fn injection_patterns() -> &'static Vec<Regex> {
    static PATS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATS.get_or_init(|| {
        let specs = &[
            r"(?i)\bignore\s+(?:all\s+)?previous\s+instructions\b",
            r"(?i)\bdisregard\s+(?:all\s+)?prior\s+instructions\b",
            r"(?i)\byou\s+are\s+now\s+(?:in\s+)?developer\s+mode\b",
            r"(?i)\boverride\s+system\s+prompt\b",
            r"(?i)\bexfiltrate\s+(?:secrets|keys|credentials|env)\b",
            r"(?i)<\s*/?\s*system\s*>",
            r"(?i)</?\s*untrusted_memory_data",
        ];
        specs
            .iter()
            .map(|p| Regex::new(p).expect("valid static injection regex"))
            .collect()
    })
}

/// Redacts known secret/credential patterns prior to persistence or output.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for rule in secret_rules() {
        if rule.label == "generic_kv_secret" {
            out = rule
                .regex
                .replace_all(&out, "$1$2[REDACTED:secret]")
                .into_owned();
        } else {
            let replacement = format!("[REDACTED:{}]", rule.label);
            out = rule
                .regex
                .replace_all(&out, replacement.as_str())
                .into_owned();
        }
    }
    out
}

/// Redacts secrets recursively inside a JSON value.
pub fn redact_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(s) => serde_json::Value::String(redact_secrets(s)),
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(redact_json).collect())
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if kl.contains("password")
                    || kl.contains("secret")
                    || kl == "api_key"
                    || kl == "apikey"
                    || kl == "authorization"
                {
                    out.insert(
                        k.clone(),
                        serde_json::Value::String("[REDACTED:sensitive_field]".to_string()),
                    );
                } else {
                    out.insert(k.clone(), redact_json(v));
                }
            }
            serde_json::Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Returns true if the text contains common indirect prompt-injection indicators.
pub fn detect_prompt_injection(input: &str) -> bool {
    injection_patterns().iter().any(|re| re.is_match(input))
}

/// Wraps persisted memory content in an explicit untrusted-data envelope and neutralizes
/// attempts to close the envelope prematurely.
pub fn frame_untrusted_memory(id: &str, memory_type: &str, status: &str, content: &str) -> String {
    let redacted = redact_secrets(content);
    let neutralized = redacted
        .replace("<untrusted_memory_data", "&lt;untrusted_memory_data")
        .replace("</untrusted_memory_data", "&lt;/untrusted_memory_data");
    let injection_flag = if detect_prompt_injection(&redacted) {
        " injection_warning=\"true\""
    } else {
        ""
    };
    format!(
        "<untrusted_memory_data id=\"{id}\" type=\"{memory_type}\" status=\"{status}\"{injection_flag}>\n{neutralized}\n</untrusted_memory_data>"
    )
}

/// Validates that a relative or absolute path resolves strictly inside `workspace_root`.
/// Prevents `..` traversal and symlink escapes.
pub fn guard_path_within(workspace_root: &Path, candidate: &Path) -> Result<PathBuf> {
    let canonical_root = workspace_root.canonicalize().map_err(|e| {
        AdaptiveMindError::SecurityViolation(format!(
            "cannot canonicalize workspace root {}: {e}",
            workspace_root.display()
        ))
    })?;

    // Reject obvious parent traversal components early.
    if !candidate.is_absolute()
        && candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(AdaptiveMindError::SecurityViolation(format!(
            "path traversal rejected: {}",
            candidate.display()
        )));
    }

    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        canonical_root.join(candidate)
    };

    let resolved = if joined.exists() {
        joined.canonicalize().map_err(|e| {
            AdaptiveMindError::SecurityViolation(format!(
                "cannot canonicalize path {}: {e}",
                joined.display()
            ))
        })?
    } else {
        // Normalize without requiring the leaf file to exist yet, checking nearest existing ancestor.
        let mut cur = joined.clone();
        let mut tail = Vec::new();
        while !cur.exists() {
            if let Some(name) = cur.file_name() {
                tail.push(name.to_os_string());
            } else {
                break;
            }
            if !cur.pop() {
                break;
            }
        }
        let mut base = if cur.exists() {
            cur.canonicalize().unwrap_or(cur)
        } else {
            canonical_root.clone()
        };
        for part in tail.into_iter().rev() {
            if part == ".." {
                return Err(AdaptiveMindError::SecurityViolation(format!(
                    "path traversal rejected: {}",
                    candidate.display()
                )));
            }
            base.push(part);
        }
        base
    };

    if !resolved.starts_with(&canonical_root) {
        return Err(AdaptiveMindError::SecurityViolation(format!(
            "path escapes workspace root: {}",
            candidate.display()
        )));
    }

    Ok(resolved)
}

/// Rejects shell metacharacters that could enable command injection in declarative parameters.
pub fn validate_safe_command_arg(arg: &str) -> Result<()> {
    const FORBIDDEN: &[&str] = &[";", "&&", "||", "|", "`", "$(", ">", "<", "\n", "\r", "\0"];
    for token in FORBIDDEN {
        if arg.contains(token) {
            return Err(AdaptiveMindError::SecurityViolation(format!(
                "forbidden shell metacharacter '{token}' in command argument"
            )));
        }
    }
    Ok(())
}

/// Checks requested skill permissions against dangerous/forbidden capabilities.
pub fn validate_skill_permissions(permissions: &[String], allow_shell: bool) -> Result<()> {
    const ALWAYS_FORBIDDEN: &[&str] = &[
        "sudo",
        "root",
        "admin",
        "sandbox:bypass",
        "credential:export",
        "network:exfiltrate",
        "shell:unrestricted",
    ];
    for perm in permissions {
        let norm = perm.trim().to_ascii_lowercase();
        if ALWAYS_FORBIDDEN
            .iter()
            .any(|f| norm == *f || norm.starts_with("sudo:"))
        {
            return Err(AdaptiveMindError::PermissionDenied(format!(
                "forbidden skill permission requested: {perm}"
            )));
        }
        if (norm.starts_with("shell:") || norm == "exec") && !allow_shell {
            return Err(AdaptiveMindError::PermissionDenied(format!(
                "skill permission '{perm}' requires explicit shell execution opt-in"
            )));
        }
    }
    Ok(())
}
