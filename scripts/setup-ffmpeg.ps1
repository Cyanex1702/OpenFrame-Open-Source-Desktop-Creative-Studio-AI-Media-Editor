param(
  [string]$FfmpegPath,
  [string]$FfprobePath
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$destination = Join-Path $projectRoot "vendor\ffmpeg\bin"

function Resolve-MediaTool {
  param(
    [Parameter(Mandatory)]
    [string]$Name,
    [string]$ExplicitPath
  )

  if ($ExplicitPath) {
    $resolved = Resolve-Path -LiteralPath $ExplicitPath -ErrorAction Stop
    return $resolved.Path
  }

  $command = Get-Command "$Name.exe" -ErrorAction SilentlyContinue
  if ($command) {
    return $command.Source
  }

  throw "$Name.exe was not found. Install a trusted FFmpeg build, add its bin directory to PATH, or pass -${Name}Path explicitly."
}

$ffmpeg = Resolve-MediaTool -Name "ffmpeg" -ExplicitPath $FfmpegPath
$ffprobe = Resolve-MediaTool -Name "ffprobe" -ExplicitPath $FfprobePath

New-Item -ItemType Directory -Path $destination -Force | Out-Null
Copy-Item -LiteralPath $ffmpeg -Destination (Join-Path $destination "ffmpeg.exe") -Force
Copy-Item -LiteralPath $ffprobe -Destination (Join-Path $destination "ffprobe.exe") -Force

Write-Host "FFmpeg tools are ready in $destination"
Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $destination "ffmpeg.exe"), (Join-Path $destination "ffprobe.exe") |
  Select-Object Path, Hash
