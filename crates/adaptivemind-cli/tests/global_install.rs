use std::{fs, process::Command};
use tempfile::TempDir;

fn install(home: &std::path::Path, target: &str) -> bool {
    Command::new(env!("CARGO_BIN_EXE_adaptivemind"))
        .current_dir(home)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("CODEX_HOME")
        .args(["install", "--scope", "global", "--yes", "--target", target])
        .status()
        .unwrap()
        .success()
}

#[test]
fn shared_clients() {
    let dir = TempDir::new().unwrap();
    let h = dir.path();
    for _ in 0..2 {
        assert!(install(h, "codex"));
        assert!(install(h, "antigravity"));
    }
    let cfg = fs::read_to_string(h.join(".codex/config.toml")).unwrap();
    let parsed: toml::Table = toml::from_str(&cfg).unwrap();
    let server = &parsed["mcp_servers"]["adaptivemind"];
    assert_eq!(server["args"].as_array().unwrap().len(), 2);
    assert_eq!(server["args"][1].as_str(), Some("--global-db"));
    assert!(h.join(".agents/skills/adaptivemind/SKILL.md").exists());
    let plugin = h.join(".gemini/config/plugins/adaptivemind");
    assert!(plugin.join("plugin.json").exists());
    let json =
        |path| serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap();
    let mcp = plugin.join("mcp_config.json");
    let data = json(mcp.clone());
    let ag = &data["mcpServers"]["adaptivemind"];
    assert_eq!(ag["command"], server["command"].as_str().unwrap());
    assert_eq!(ag["args"], serde_json::json!(["mcp", "--global-db"]));
    let standalone = h.join(".gemini/config/mcp_config.json");
    fs::write(&standalone,r#"{"mcpServers":{"other":{"command":"keep"},"adaptivemind":{"command":"old","env":{"A":"B"}}}}"#).unwrap();
    assert!(install(h, "antigravity"));
    let updated = json(standalone);
    assert_eq!(updated["mcpServers"]["other"]["command"], "keep");
    assert_eq!(
        updated["mcpServers"]["adaptivemind"]["command"],
        ag["command"]
    );
    assert_eq!(updated["mcpServers"]["adaptivemind"]["env"]["A"], "B");
    assert!(!mcp.exists());
}

#[test]
fn invalid_user_config_survives() {
    let dir = TempDir::new().unwrap();
    for (target, file) in [
        ("codex", ".codex/config.toml"),
        ("antigravity", ".gemini/config/mcp_config.json"),
    ] {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "[broken").unwrap();
        assert!(!install(dir.path(), target));
        assert_eq!(fs::read_to_string(path).unwrap(), "[broken");
    }
}

#[test]
#[cfg(any(
    all(
        target_arch = "x86_64",
        any(windows, target_os = "linux", target_os = "macos")
    ),
    all(target_arch = "aarch64", target_os = "macos")
))]
fn archive_install_and_checksum_rejection() {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("test home");
    fs::create_dir(&home).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cmd = if cfg!(windows) {
        let mut ps = Command::new("powershell.exe");
        ps.env_remove("PSModulePath").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
$ErrorActionPreference='Stop'
$asset='adaptivemind-windows-x86_64.zip'
Compress-Archive -LiteralPath $env:TEST_BIN -DestinationPath $asset
function Invoke-WebRequest {
    param($Uri,$OutFile,[switch]$UseBasicParsing)
    Copy-Item -LiteralPath (Split-Path $Uri -Leaf) -Destination $OutFile
}
$script=[scriptblock]::Create((Get-Content -Raw (Join-Path $env:TEST_ROOT 'scripts/install.ps1')))
$dest=Join-Path $env:USERPROFILE 'bin'
('0'*64 + '  ' + $asset) | Set-Content checksums.txt -Encoding ascii
try { & $script -InstallDir $dest -SkipPath; throw 'accepted invalid checksum' }
catch { if ($_.Exception.Message -notlike 'SHA-256 verification failed*') { throw } }
if (Test-Path $dest) { throw 'wrote binary before validation' }
((Get-FileHash $asset).Hash + '  ' + $asset) | Set-Content checksums.txt -Encoding ascii
& $script -InstallDir $dest -SkipPath
& $script -InstallDir $dest -SkipPath
"#,
        ]);
        ps
    } else {
        let mut sh = Command::new("bash");
        sh.args(["-ec",r#"
case "$(uname -s):$(uname -m)" in
  Linux:x86_64) asset=adaptivemind-linux-x86_64.tar.gz ;;
  Darwin:arm64) asset=adaptivemind-macos-aarch64.tar.gz ;;
  Darwin:x86_64) asset=adaptivemind-macos-x86_64.tar.gz ;;
  *) exit 1 ;;
esac
tar -czf "$asset" -C "$(dirname "$TEST_BIN")" adaptivemind
cp "$TEST_ROOT/scripts/install.sh" install.sh
curl() { cp "./$(basename "$2")" "$4"; }
export -f curl
printf '%064d  %s\n' 0 "$asset" > checksums.txt
if bash install.sh 2>error; then exit 1; fi
grep -q 'SHA-256 verification failed' error
test ! -e "$HOME/.local/bin/adaptivemind"
if command -v sha256sum >/dev/null; then sha256sum "$asset"; else shasum -a 256 "$asset"; fi > checksums.txt
bash install.sh
bash install.sh
"#]);
        sh
    };
    let output = cmd
        .current_dir(dir.path())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("TEST_BIN", env!("CARGO_BIN_EXE_adaptivemind"))
        .env("TEST_ROOT", root)
        .env_remove("CODEX_HOME")
        .env_remove("ADAPTIVEMIND_INSTALL_DIR")
        .env_remove("ADAPTIVEMIND_VERSION")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(home.join(".codex/config.toml").exists());
    assert!(home
        .join(".gemini/config/plugins/adaptivemind/mcp_config.json")
        .exists());
    assert!(home.join(".adaptivemind/adaptivemind.db").exists());
}
