param(
    [string]$Version = "latest",
    [string]$InstallDir = "$env:LOCALAPPDATA\AdaptiveMind\bin",
    [switch]$SkipPath,
    [switch]$SkipPlugin,
    [switch]$Codex,
    [switch]$SkipCodex,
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
    $Checksums = Join-Path $TempDir "checksums.txt"
    Invoke-WebRequest -Uri ($DownloadUrl -replace '/[^/]+$', '/checksums.txt') -OutFile $Checksums -UseBasicParsing
    $Pattern = '^([a-fA-F0-9]{64})  ' + [regex]::Escape($AssetName) + '$'
    $Entries = @(Get-Content -LiteralPath $Checksums | Where-Object { $_ -match $Pattern })
    if ($Entries.Count -ne 1 -or $Entries[0].Substring(0,64) -ne (Get-FileHash -LiteralPath $ZipPath -Algorithm SHA256).Hash) {
        throw "SHA-256 verification failed for $AssetName"
    }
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
    if (-not $SkipPath -and $PathEntries -notcontains $InstallDir) {
        $NewPath = (@($PathEntries) + $InstallDir) -join ";"
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "==> Added $InstallDir to your User PATH (restart open terminals to pick it up)." -ForegroundColor Green
    }

    & $ExeDst check-mcp
    if ($LASTEXITCODE -ne 0) { throw "AdaptiveMind MCP check failed" }
    $Targets = @()
    if (-not $SkipCodex) { $Targets += "codex" }
    if (-not $SkipPlugin) { $Targets += "antigravity" }
    if ($OpenCode) { $Targets += "opencode" }
    foreach ($Mode in "--dry-run", "--yes") {
        foreach ($Target in $Targets) {
            & $ExeDst install --target $Target --scope global $Mode
            if ($LASTEXITCODE -ne 0) { throw "Failed to configure $Target" }
        }
    }
    Write-Host "AdaptiveMind installed. Restart your clients and review MCP and hook permissions." -ForegroundColor Green
} finally {
    Remove-Item -Path $TempDir -Recurse -Force -ErrorAction SilentlyContinue
}
