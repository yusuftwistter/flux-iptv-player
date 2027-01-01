# Downloads the pinned Windows CPU llama-server used by the lightweight local model.
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Tag = 'b13887'
$Dest = Join-Path $Root 'src-tauri\lib\llama'
$Url = "https://github.com/ggml-org/llama.cpp/releases/download/$Tag/llama-$Tag-bin-win-cpu-x64.zip"

if (Test-Path (Join-Path $Dest 'llama-server.exe')) {
  Write-Host "llama-server.exe already present in $Dest"
  exit 0
}

$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("flux-llama-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null
try {
  $Zip = Join-Path $Tmp 'llama.zip'
  Invoke-WebRequest -Uri $Url -OutFile $Zip
  Expand-Archive -Path $Zip -DestinationPath $Tmp -Force
  $Server = Get-ChildItem -Path $Tmp -Recurse -Filter 'llama-server.exe' | Select-Object -First 1
  if (-not $Server) { throw 'llama-server.exe was not found in the downloaded archive.' }
  New-Item -ItemType Directory -Path $Dest -Force | Out-Null
  Copy-Item $Server.FullName (Join-Path $Dest 'llama-server.exe') -Force
  Get-ChildItem -Path $Server.DirectoryName -Filter '*.dll' | ForEach-Object {
    Copy-Item $_.FullName (Join-Path $Dest $_.Name) -Force
  }
  Write-Host "Installed CPU llama-server into $Dest"
}
finally {
  Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
