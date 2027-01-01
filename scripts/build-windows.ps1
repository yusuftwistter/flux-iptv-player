# FluxIPTV — Fast Local-SSD Production Builder for Windows (.exe + NSIS/MSI installers)
$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $PSScriptRoot
$LocalBuild = Join-Path $env:LOCALAPPDATA "FluxIPTV-Workspace"
$CargoTarget = Join-Path $env:LOCALAPPDATA "FluxIPTV-CargoTarget"
$ReleaseOut = Join-Path $ProjectRoot "release"

Write-Host "==> Syncing project to local SSD: $LocalBuild" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $LocalBuild | Out-Null
robocopy $ProjectRoot $LocalBuild /MIR /XD node_modules target dist release .git /NFL /NDL /NJH /NJS /NP | Out-Null

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = $CargoTarget

Push-Location $LocalBuild
try {
    if (-not (Test-Path "node_modules")) {
        npm install --no-audit --no-fund
    }
    if (-not (Test-Path "src-tauri\lib\libmpv-2.dll")) {
        npx tauri-plugin-libmpv-api setup-lib
    }
    Write-Host "==> Building FluxIPTV Release Bundle (Windows)..." -ForegroundColor Cyan
    npm run tauri build
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $ReleaseOut | Out-Null
$ExePath = Join-Path $CargoTarget "release\fluxiptv.exe"
if (Test-Path $ExePath) {
    Copy-Item $ExePath $ReleaseOut -Force
}
$BundleDir = Join-Path $CargoTarget "release\bundle"
if (Test-Path $BundleDir) {
    Copy-Item "$BundleDir\*" $ReleaseOut -Recurse -Force
}
if (Test-Path "$ProjectRoot\src-tauri\lib\*.dll") {
    Copy-Item "$ProjectRoot\src-tauri\lib\*.dll" $ReleaseOut -Force
}
Write-Host "==> Done! Release artifacts copied to: $ReleaseOut" -ForegroundColor Green
