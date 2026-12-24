use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use tempfile::TempDir;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_adaptivemind")
}

#[test]
fn cli_lifecycle_and_safe_adapter_install() {
    let tmp = TempDir::new().unwrap();
    let cfg_home = TempDir::new().unwrap();

    // Create a sample file to scan.
    std::fs::write(tmp.path().join("README.md"), "# Sample\n").unwrap();

    // 1. init
    let out = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "--json",
            "init",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "init stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. doctor
    let doc = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "--json",
            "doctor",
        ])
        .output()
        .unwrap();
    assert!(doc.status.success());
    let doc_json: serde_json::Value = serde_json::from_slice(&doc.stdout).unwrap();
    assert_eq!(doc_json["healthy"], true);

    // 3. install dry-run & real into isolated TempDir (NEVER real home dir)
    let dry = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "install",
            "--target",
            "all",
            "--config-home",
            cfg_home.path().to_str().unwrap(),
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(dry.status.success());
    assert!(!cfg_home.path().join(".codex/config.toml").exists());

    // Pre-create config.toml and hooks.json to verify backup & deep merge.
    std::fs::create_dir_all(cfg_home.path().join(".codex")).unwrap();
    std::fs::write(
        cfg_home.path().join(".codex/config.toml"),
        "model = \"test\"\n",
    )
    .unwrap();
    std::fs::write(
        cfg_home.path().join(".codex/hooks.json"),
        serde_json::to_string_pretty(&serde_json::json!({
            "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo user-pre"}]}],
                "PostToolUse": [{"matcher": "Edit", "hooks": [{"type": "command", "command": "echo user-post"}]}]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let inst = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "install",
            "--target",
            "all",
            "--config-home",
            cfg_home.path().to_str().unwrap(),
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(
        inst.status.success(),
        "install stderr: {}",
        String::from_utf8_lossy(&inst.stderr)
    );
    let updated_cfg = std::fs::read_to_string(cfg_home.path().join(".codex/config.toml")).unwrap();
    assert!(updated_cfg.contains("[mcp_servers.adaptivemind]"));
    assert!(updated_cfg.contains("model = \"test\""));

    // Verify hooks.json deep merge preserved user hooks and added AdaptiveMind hooks idempotently.
    let hooks_after: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(cfg_home.path().join(".codex/hooks.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        hooks_after["hooks"]["PreToolUse"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        hooks_after["hooks"]["PostToolUse"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(hooks_after["hooks"]["PostToolUseFailure"].is_array());

    // Re-running install must NOT duplicate AdaptiveMind hooks.
    let inst2 = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "install",
            "--target",
            "codex",
            "--config-home",
            cfg_home.path().to_str().unwrap(),
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(inst2.status.success());
    let hooks_reinstall: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(cfg_home.path().join(".codex/hooks.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        hooks_reinstall["hooks"]["PostToolUse"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Verify OpenCode real schema: root opencode.json -> mcp.servers.adaptivemind.
    let oc_after: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(cfg_home.path().join("opencode.json")).unwrap(),
    )
    .unwrap();
    assert!(oc_after["mcp"]["servers"]["adaptivemind"].is_object());

    // Verify Antigravity snippet written.
    assert!(cfg_home
        .path()
        .join(".antigravity/adaptivemind-mcp.json")
        .exists());

    let has_bak = std::fs::read_dir(cfg_home.path().join(".codex"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".bak."));
    assert!(has_bak, "expected timestamped backup file");

    // 4. hook-ingest normal + loop guard
    let mut child = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "hook-ingest",
            "--source",
            "codex",
            "--event",
            "post_tool_use",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(br#"{"tool_name":"shell","command":"echo ok","exit_code":0}"#)
        .unwrap();
    assert!(child.wait().unwrap().success());

    // Loop guard must suppress ingestion cleanly.
    let mut guarded = Command::new(bin_path())
        .env("ADAPTIVEMIND_HOOK_ACTIVE", "1")
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "hook-ingest",
            "--source",
            "codex",
            "--event",
            "post_tool_use",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    guarded
        .stdin
        .as_mut()
        .unwrap()
        .write_all(br#"{"tool_name":"shell","command":"echo should-not-ingest","exit_code":1}"#)
        .unwrap();
    assert!(guarded.wait().unwrap().success());

    // 5. benchmark --json
    let bench = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "--json",
            "benchmark",
        ])
        .output()
        .unwrap();
    assert!(bench.status.success());
    let bench_json: serde_json::Value = serde_json::from_slice(&bench.stdout).unwrap();
    assert_eq!(bench_json["modes"].as_array().unwrap().len(), 4);

    // 6. stats & uninstall
    let uninst = Command::new(bin_path())
        .args([
            "--workspace",
            tmp.path().to_str().unwrap(),
            "uninstall",
            "--target",
            "all",
            "--config-home",
            cfg_home.path().to_str().unwrap(),
            "--yes",
        ])
        .output()
        .unwrap();
    assert!(uninst.status.success());
    let cleaned = std::fs::read_to_string(cfg_home.path().join(".codex/config.toml")).unwrap();
    assert!(!cleaned.contains("[mcp_servers.adaptivemind]"));
    let hooks_cleaned: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(cfg_home.path().join(".codex/hooks.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        hooks_cleaned["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        hooks_cleaned["hooks"]["PostToolUse"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(!cfg_home
        .path()
        .join(".antigravity/adaptivemind-mcp.json")
        .exists());
}

#[test]
fn mcp_stdio_end_to_end_protocol_test() {
    let tmp = TempDir::new().unwrap();
    let mut child = Command::new(bin_path())
        .args(["--workspace", tmp.path().to_str().unwrap(), "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize
    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "am-test-client", "version": "0.1.0"}
        }
    });
    writeln!(stdin, "{init_req}").unwrap();
    stdin.flush().unwrap();

    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let init_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init_resp["id"], 1);
    assert!(
        init_resp.get("result").is_some(),
        "expected result, got: {init_resp}"
    );

    // 2. notifications/initialized
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
    .unwrap();
    stdin.flush().unwrap();

    // 3. tools/list — assert our 8 consolidated tools exist
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
    )
    .unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let list_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(
        tools.len(),
        8,
        "expected 8 consolidated MCP tools, got: {tools:?}"
    );

    // 4. tools/call am_memory record -> am_stats
    writeln!(
        stdin,
        "{}",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "am_memory",
                "arguments": {
                    "action": "record",
                    "memory_type": "semantic",
                    "title": "MCP Test Fact",
                    "content": "STDIO protocol verified",
                    "confidence": 0.95,
                    "status": "verified"
                }
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let call_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(call_resp["id"], 3);
    assert!(
        call_resp.get("result").is_some(),
        "am_memory failed: {call_resp}"
    );

    writeln!(
        stdin,
        "{}",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {"name": "am_stats", "arguments": {}}
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let stats_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(stats_resp["id"], 4);
    assert!(stats_resp["result"].to_string().contains("memories_total"));

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn mcp_multi_project_isolation_and_global_scope_test() {
    let dir_a = TempDir::new().unwrap();
    let dir_b = TempDir::new().unwrap();
    let nonexistent = dir_a.path().join("does-not-exist");

    let mut child = Command::new(bin_path())
        .args(["--workspace", dir_a.path().to_str().unwrap(), "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize + notifications/initialized
    writeln!(
        stdin,
        "{}",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "am-multi-project-test", "version": "0.1.0"}
            }
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let init_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init_resp["id"], 1);
    assert!(init_resp.get("result").is_some());

    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
    .unwrap();
    stdin.flush().unwrap();

    let mut send_recv = |req: serde_json::Value| -> serde_json::Value {
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    // Helper to extract the inner JSON payload from MCP tool text content.
    let parse_tool_payload = |resp: &serde_json::Value| -> serde_json::Value {
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("expected tool text content in {resp}"));
        serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("invalid JSON tool text '{text}': {e}"))
    };

    // 2. Record project-scoped memory in dir_b via workspace_path
    let rec_b = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "record",
                "workspace_path": dir_b.path().to_str().unwrap(),
                "memory_type": "semantic",
                "title": "Project B Secret Fact",
                "content": "UniqueTokenBeta99 only belongs to project B",
                "confidence": 0.95,
                "status": "verified"
            }
        }
    })));
    assert_eq!(rec_b["ok"], true, "record in dir_b failed: {rec_b}");

    // 3. Search from dir_a (no workspace_path) must NOT return dir_b's memory
    let search_a = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "search",
                "query": "UniqueTokenBeta99"
            }
        }
    })));
    assert_eq!(search_a["ok"], true);
    assert!(
        !search_a.to_string().contains("UniqueTokenBeta99"),
        "dir_b project memory leaked into dir_a search: {search_a}"
    );

    // 4. Search with workspace_path=dir_b MUST return dir_b's memory
    let search_b = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "search",
                "workspace_path": dir_b.path().to_str().unwrap(),
                "query": "UniqueTokenBeta99"
            }
        }
    })));
    assert_eq!(search_b["ok"], true);
    assert!(
        search_b.to_string().contains("UniqueTokenBeta99"),
        "expected dir_b memory in dir_b search: {search_b}"
    );

    // 5. Record a global-scoped memory; visible from both dir_a and dir_b
    let rec_global = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "record",
                "scope": "global",
                "memory_type": "semantic",
                "title": "Global Shared Fact",
                "content": "GlobalTokenGamma77 shared across all projects",
                "confidence": 0.95,
                "status": "verified"
            }
        }
    })));
    assert_eq!(rec_global["ok"], true, "global record failed: {rec_global}");

    let search_global_a = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "search",
                "query": "GlobalTokenGamma77"
            }
        }
    })));
    assert_eq!(search_global_a["ok"], true);
    assert!(
        search_global_a.to_string().contains("GlobalTokenGamma77"),
        "expected global memory in dir_a search: {search_global_a}"
    );

    let search_global_b = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "search",
                "workspace_path": dir_b.path().to_str().unwrap(),
                "query": "GlobalTokenGamma77"
            }
        }
    })));
    assert_eq!(search_global_b["ok"], true);
    assert!(
        search_global_b.to_string().contains("GlobalTokenGamma77"),
        "expected global memory in dir_b search: {search_global_b}"
    );

    // 6. Non-existent workspace_path returns {"ok": false, "error": ...} without crashing server
    let bad_ws = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": {
            "name": "am_memory",
            "arguments": {
                "action": "search",
                "workspace_path": nonexistent.to_str().unwrap(),
                "query": "anything"
            }
        }
    })));
    assert_eq!(
        bad_ws["ok"], false,
        "expected ok=false for bad workspace_path: {bad_ws}"
    );
    assert!(
        bad_ws["error"].as_str().is_some(),
        "expected error message: {bad_ws}"
    );

    // Confirm server is still responsive after the error
    let stats_after = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "am_stats",
            "arguments": {"global": true}
        }
    })));
    assert_eq!(
        stats_after["ok"], true,
        "server unresponsive after error: {stats_after}"
    );

    // 7. Verify SWM am_world(action="predict") and enriched am_context(action="prepare")
    let pred_resp = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "am_world",
            "arguments": {
                "action": "predict",
                "transition_action": "cargo test"
            }
        }
    })));
    assert_eq!(pred_resp["ok"], true, "predict failed: {pred_resp}");
    assert!(
        pred_resp["data"]["predicted_outcome"].is_string(),
        "expected predicted_outcome in {pred_resp}"
    );

    let ctx_resp = parse_tool_payload(&send_recv(serde_json::json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": {
            "name": "am_context",
            "arguments": {
                "action": "prepare",
                "query": "cargo test"
            }
        }
    })));
    assert_eq!(ctx_resp["ok"], true, "prepare failed: {ctx_resp}");
    assert!(
        ctx_resp["data"]["active_skills"].is_array(),
        "expected active_skills array in {ctx_resp}"
    );
    assert!(
        ctx_resp["data"]["reward_criteria"].is_array(),
        "expected reward_criteria array in {ctx_resp}"
    );

    drop(stdin);
    let _ = child.wait();
}
