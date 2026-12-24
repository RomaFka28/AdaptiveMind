param(
    [string]$Version = "latest",
    [string]$InstallDir = "$env:LOCALAPPDATA\AdaptiveMind\bin",
    [switch]$SkipPlugin,
    [switch]$Codex,
    [switch]$OpenCode
)

$ErrorActionPreference = "Stop"
$Repo = "RomaFka28/AdaptiveMind"
$AssetName = "adaptivemind-windows-x86_64.zip"

$DownloadUrl = if ($Version -eq "latest") {
    "https://github.com/$Repo/releases/latest/download/$AssetName"
} else {
    "https://github.com/$Repo/releases/download/$Version/$AssetName"
}

Write-Host "==> Downloading AdaptiveMind ($Version) from $DownloadUrl ..." -ForegroundColor Cyan
$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("adaptivemind-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TempDir | Out-Null

try {
    $ZipPath = Join-Path $TempDir $AssetName
    $ExtractDir = Join-Path $TempDir "extract"
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $ZipPath -UseBasicParsing
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $ExeSrc = Join-Path $ExtractDir "adaptivemind.exe"
    $ExeDst = Join-Path $InstallDir "adaptivemind.exe"
    if (Test-Path $ExeDst) {
        try {
            Remove-Item $ExeDst -Force -ErrorAction Stop
        } catch {
            $OldPath = Join-Path $InstallDir ("adaptivemind.old." + (Get-Date -Format "yyyyMMddHHmmss") + ".exe")
            Rename-Item -Path $ExeDst -NewName (Split-Path $OldPath -Leaf) -Force
        }
    }
    Copy-Item -Path $ExeSrc -Destination $ExeDst -Force
    Write-Host "==> Installed binary to $ExeDst" -ForegroundColor Green

    # Add InstallDir to User PATH if missing.
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $PathEntries = @()
    if ($UserPath) {
        $PathEntries = $UserPath -split ";" | Where-Object { $_ -ne "" }
    }
    if ($PathEntries -notcontains $InstallDir) {
        $NewPath = (@($PathEntries) + $InstallDir) -join ";"
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "==> Added $InstallDir to your User PATH (restart open terminals to pick it up)." -ForegroundColor Green
    }

    # Install Antigravity plugin bundle if Antigravity config exists.
    $AgyConfigDir = Join-Path $env:USERPROFILE ".gemini\config"
    $PluginSrc = Join-Path $ExtractDir "plugin"
    if (-not $SkipPlugin -and (Test-Path $AgyConfigDir) -and (Test-Path $PluginSrc)) {
        $PluginDst = Join-Path $AgyConfigDir "plugins\adaptivemind"
        New-Item -ItemType Directory -Force -Path $PluginDst | Out-Null

        $StandaloneMcp = Join-Path $AgyConfigDir "mcp_config.json"
        $HasStandaloneServer = $false
        if (Test-Path $StandaloneMcp) {
            try {
                $McpJson = Get-Content -Path $StandaloneMcp -Raw | ConvertFrom-Json
                if ($McpJson.mcpServers -and $McpJson.mcpServers.PSObject.Properties.Name -contains "adaptivemind") {
                    $HasStandaloneServer = $true
                }
            } catch {}
        }

        Copy-Item -Path (Join-Path $PluginSrc "*") -Destination $PluginDst -Recurse -Force
        if ($HasStandaloneServer) {
            $PluginMcp = Join-Path $PluginDst "mcp_config.json"
            if (Test-Path $PluginMcp) { Remove-Item $PluginMcp -Force }
            Write-Host "==> Installed AdaptiveMind plugin to $PluginDst" -ForegroundColor Green
            Write-Host "    Note: skipped plugin/mcp_config.json because your standalone mcp_config.json already defines 'adaptivemind'." -ForegroundColor Yellow
        } else {
            Write-Host "==> Installed AdaptiveMind plugin (with MCP + rule + skill) to $PluginDst" -ForegroundColor Green
        }
    }

    if ($Codex) {
        Write-Host "==> Configuring Codex integration..." -ForegroundColor Cyan
        & $ExeDst install --target codex --scope global --yes
    }
    if ($OpenCode) {
        Write-Host "==> Configuring OpenCode integration..." -ForegroundColor Cyan
        & $ExeDst install --target opencode --scope global --yes
    }

    Write-Host ""
    Write-Host "AdaptiveMind installed! Quick check:" -ForegroundColor Green
    Write-Host "  adaptivemind stats --global-db"
    Write-Host "  adaptivemind projects --global-db"
} finally {
    Remove-Item -Path $TempDir -Recurse -Force -ErrorAction SilentlyContinue
}
