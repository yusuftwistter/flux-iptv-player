# FluxIPTV — Fast Local-SSD Dev Runner (ideal when project lives on a network/mapped drive like Z:)
$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
$LocalBuild = Join-Path $env:LOCALAPPDATA "FluxIPTV-Workspace"

Write-Host "==> Syncing source files to fast local SSD: $LocalBuild" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $LocalBuild | Out-Null

# Sync project source (excluding heavy build artifacts)
robocopy $ProjectRoot $LocalBuild /MIR /XD node_modules target dist release .git /NFL /NDL /NJH /NJS /NP | Out-Null

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "FluxIPTV-CargoTarget"

Push-Location $LocalBuild
try {
    if (-not (Test-Path "node_modules")) {
        Write-Host "==> Installing npm dependencies..." -ForegroundColor Cyan
        npm install --no-audit --no-fund
    }
    if (-not (Test-Path "src-tauri\lib\libmpv-2.dll")) {
        Write-Host "==> Downloading libmpv native libraries..." -ForegroundColor Cyan
        npx tauri-plugin-libmpv-api setup-lib
    }
    Write-Host "==> Starting FluxIPTV (Tauri v2 + libmpv)..." -ForegroundColor Green
    npm run tauri dev
} finally {
    Pop-Location
}
