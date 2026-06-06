# Sync amneziette to the Fedora laptop over SSH.
#
# Usage:
#   .\sync.ps1                 # push code (src + helper + data + install-system.sh)
#   .\sync.ps1 -Run            # push then launch `amneziette` in a new ssh session
#   .\sync.ps1 -Install        # push then run install-system.sh (sudo) on remote
#   .\sync.ps1 -Logs           # tail journalctl on remote (for debugging)
#   .\sync.ps1 -Host other.ip  # override target host
#
# Requires: OpenSSH client (built into Windows 10+) and an authorized SSH key.

[CmdletBinding()]
param(
    [string]$Host = 'mrcook1e@192.168.1.23',
    [int]$Port = 22,
    [string]$RemoteDir = '~/amneziette',
    [switch]$Run,
    [switch]$Install,
    [switch]$Logs,
    [switch]$NoEditableReinstall
)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot

# Files / dirs to ship. Anything not listed stays local.
$paths = @(
    'src',
    'helper',
    'data',
    'install-system.sh',
    'pyproject.toml',
    'README.md'
)

# Make sure remote dir exists.
ssh -p $Port $Host "mkdir -p '$RemoteDir/src/amneziette' '$RemoteDir/helper' '$RemoteDir/data'" | Out-Null

Write-Host "==> Syncing to ${Host}:${RemoteDir}" -ForegroundColor Cyan
foreach ($p in $paths) {
    if (-not (Test-Path $p)) { continue }
    # -r handles dirs; -p preserves mtime so unchanged files can be skipped by Python's bytecode cache
    scp -P $Port -r -p $p "${Host}:${RemoteDir}/" 2>&1 | ForEach-Object {
        if ($_ -match 'error|denied|refused') { Write-Host $_ -ForegroundColor Red }
        else                                   { Write-Host "  $_" }
    }
}

# Make helper executable on remote.
ssh -p $Port $Host "chmod +x '$RemoteDir/helper/amneziette-helper' '$RemoteDir/install-system.sh' 2>/dev/null" | Out-Null

# Bust Python bytecode cache so edits take effect even when mtime check fails.
ssh -p $Port $Host "find '$RemoteDir/src' -name __pycache__ -prune -exec rm -rf {} + 2>/dev/null" | Out-Null

# Re-install editable wheel only if pyproject changed (or forced).
if (-not $NoEditableReinstall) {
    Write-Host "==> Refreshing editable install" -ForegroundColor Cyan
    ssh -p $Port $Host "cd '$RemoteDir' && pip install --user -e . --quiet 2>&1 | tail -5"
}

if ($Install) {
    Write-Host "==> Installing system bits (sudo)" -ForegroundColor Cyan
    ssh -t -p $Port $Host "cd '$RemoteDir' && sudo ./install-system.sh"
}

if ($Logs) {
    Write-Host "==> Tailing journal (Ctrl+C to stop)" -ForegroundColor Cyan
    ssh -t -p $Port $Host "journalctl -f --user"
    return
}

if ($Run) {
    Write-Host "==> Launching amneziette" -ForegroundColor Cyan
    ssh -t -p $Port $Host "cd '$RemoteDir' && amneziette"
    return
}

Write-Host "==> Done" -ForegroundColor Green
