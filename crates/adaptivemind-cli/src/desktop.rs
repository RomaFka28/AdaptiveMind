use super::{backup_file, write_json_with_backup};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const SKILL: &str = include_str!("../../../plugin/skills/adaptivemind/SKILL.md");
const FILES: &[(&str, &str)] = &[
    ("plugin.json", include_str!("../../../plugin/plugin.json")),
    (
        "rules/AGENTS.md",
        include_str!("../../../plugin/rules/AGENTS.md"),
    ),
    ("skills/adaptivemind/SKILL.md", SKILL),
    (
        "assets/logo.svg",
        include_str!("../../../plugin/assets/logo.svg"),
    ),
    ("README.md", include_str!("../../../plugin/README.md")),
];

pub fn codex_dir(base: &Path, scope: &str, explicit: bool) -> PathBuf {
    if scope == "global" && !explicit {
        if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|s| !s.is_empty()) {
            return dir.into();
        }
    }
    base.join(".codex")
}

fn put(path: &Path, body: &str, dry: bool) -> Result<String> {
    if dry {
        return Ok(format!("[dry-run] Would install {}", path.display()));
    }
    if path.exists() {
        if fs::read(path)? == body.as_bytes() {
            return Ok(format!("Already installed {}", path.display()));
        }
        backup_file(path)?;
    }
    fs::create_dir_all(path.parent().context("missing parent")?)?;
    fs::write(path, body)?;
    Ok(format!("Installed {}", path.display()))
}
const SKILL_PATH: &str = ".agents/skills/adaptivemind/SKILL.md";
pub fn skill(base: &Path, dry: bool) -> Result<String> {
    put(&base.join(SKILL_PATH), SKILL, dry)
}
fn remove_owned(path: &Path, body: &str) -> Result<()> {
    if path.exists() && fs::read(path)? == body.as_bytes() {
        fs::remove_file(path)?;
    }
    Ok(())
}
pub fn remove_skill(base: &Path) -> Result<()> {
    remove_owned(&base.join(SKILL_PATH), SKILL)
}
const PLUGIN: &str = ".gemini/config/plugins/adaptivemind";
pub fn remove_plugin(base: &Path) -> Result<()> {
    let dir = base.join(PLUGIN);
    for (file, body) in FILES {
        remove_owned(&dir.join(file), body)?;
    }
    let mcp = dir.join("mcp_config.json");
    if mcp.exists() {
        let data: Value = serde_json::from_slice(&fs::read(&mcp)?)?;
        let bin = super::clean_display_path(&std::env::current_exe()?);
        if data
            == json!({"mcpServers":{"adaptivemind":{"command":bin,"args":["mcp","--global-db"]}}})
        {
            fs::remove_file(mcp)?;
        }
    }
    Ok(())
}

pub fn antigravity(base: &Path, bin: &str, dry: bool) -> Result<Vec<String>> {
    let dir = base.join(PLUGIN);
    let standalone = base.join(".gemini/config/mcp_config.json");
    let bundled = dir.join("mcp_config.json");
    let mut data: Value = if standalone.exists() {
        serde_json::from_slice(&fs::read(&standalone)?)
            .context("invalid Antigravity mcp_config.json")?
    } else {
        json!({})
    };
    if !data.is_object() || data.get("mcpServers").is_some_and(|s| !s.is_object()) {
        bail!("invalid Antigravity mcpServers");
    }
    let external = data["mcpServers"].get("adaptivemind").is_some();
    let dest = if external { &standalone } else { &bundled };
    if !external {
        data = json!({"mcpServers":{"adaptivemind":{}}});
    }
    let server = data["mcpServers"]["adaptivemind"]
        .as_object_mut()
        .context("invalid adaptivemind server")?;
    server.insert("command".into(), json!(bin));
    server.insert("args".into(), json!(["mcp", "--global-db"]));
    let mut actions = vec![write_json_with_backup(dest, &data, dry)?];
    if external && bundled.exists() && !dry {
        backup_file(&bundled)?;
        fs::remove_file(bundled)?;
    }
    for (file, body) in FILES {
        actions.push(put(&dir.join(file), body, dry)?);
    }
    Ok(actions)
}

pub fn check_mcp() -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["mcp", "--global-db"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().context("missing MCP stdin")?;
    let output = child.stdout.take().context("missing MCP stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output).lines();
        let mut request = |msg: Value| -> Result<Value> {
            writeln!(input, "{msg}")?;
            if msg.get("id").is_none() {
                return Ok(Value::Null);
            }
            let reply: Value = serde_json::from_str(&lines.next().context("MCP exited")??)?;
            if reply["id"] != msg["id"] || reply.get("result").is_none() {
                bail!("MCP request failed: {}", msg["method"]);
            }
            Ok(reply)
        };
        let result = (|| -> Result<()> {
            request(
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"adaptivemind-check","version":env!("CARGO_PKG_VERSION")}}}),
            )?;
            request(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
            let reply = request(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}))?;
            let tools = reply["result"]["tools"]
                .as_array()
                .context("missing MCP tools")?;
            for name in [
                "am_context",
                "am_observe",
                "am_learn",
                "am_memory",
                "am_world",
                "am_skill",
                "am_stats",
                "am_verify",
            ] {
                if !tools.iter().any(|t| t["name"] == name) {
                    bail!("missing MCP tool {name}");
                }
            }
            println!("AdaptiveMind MCP OK ({} tools)", tools.len());
            Ok(())
        })();
        let _ = tx.send(result);
    });
    let result = rx.recv_timeout(Duration::from_secs(30));
    let _ = child.kill();
    child.wait()?;
    result.context("MCP check did not finish")?
}
