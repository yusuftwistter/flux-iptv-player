$ErrorActionPreference = "Stop"

$destDir = Join-Path $PSScriptRoot "..\src-tauri\lib"
$destDll = Join-Path $destDir "libmpv-2.dll"
New-Item -ItemType Directory -Force -Path $destDir | Out-Null

if ((Test-Path $destDll) -and ((Get-Item $destDll).Length -gt 10MB)) {
    Write-Host "libmpv-2.dll already present ($((Get-Item $destDll).Length) bytes)"
    exit 0
}

$headers = @{
    "User-Agent" = "FluxIPTV-Player-CI"
    "Accept"     = "application/vnd.github+json"
}
$release = Invoke-RestMethod -Headers $headers -Uri "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest"
$asset = $release.assets |
    Where-Object { $_.name -match '^mpv-dev-x86_64-\d' -and $_.name -notmatch 'x86_64-v3' } |
    Select-Object -First 1

if (-not $asset) {
    throw "mpv-dev-x86_64 archive was not found in the latest shinchiro release."
}

$work = Join-Path $env:RUNNER_TEMP "flux-libmpv"
if (-not $work) { $work = Join-Path $env:TEMP "flux-libmpv" }
New-Item -ItemType Directory -Force -Path $work | Out-Null
$archive = Join-Path $work $asset.name
Write-Host "Downloading $($asset.name)"
Invoke-WebRequest -Headers $headers -Uri $asset.browser_download_url -OutFile $archive

$extract = Join-Path $work "extract"
New-Item -ItemType Directory -Force -Path $extract | Out-Null
& 7z x $archive "-o$extract" -y | Out-Host
if ($LASTEXITCODE -ne 0) {
    throw "Failed to extract $($asset.name)"
}

$dll = Get-ChildItem -Path $extract -Recurse -Filter "libmpv-2.dll" | Select-Object -First 1
if (-not $dll) {
    throw "libmpv-2.dll was not found in $($asset.name)"
}

Copy-Item $dll.FullName $destDll -Force
if ((Get-Item $destDll).Length -lt 10MB) {
    throw "Downloaded libmpv-2.dll is too small."
}
Write-Host "Installed $destDll ($((Get-Item $destDll).Length) bytes)"
