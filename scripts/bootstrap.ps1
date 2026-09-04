$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot

Push-Location $projectRoot
try {
  npm.cmd ci
  if ($LASTEXITCODE -ne 0) { throw "npm ci failed with exit code $LASTEXITCODE" }

  & (Join-Path $PSScriptRoot "setup-ffmpeg.ps1")
  if ($LASTEXITCODE -ne 0) { throw "FFmpeg setup failed with exit code $LASTEXITCODE" }

  Write-Host "OpenFrame is ready. Run: npm.cmd run tauri:dev"
} finally {
  Pop-Location
}
