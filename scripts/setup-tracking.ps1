$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Join-Path $env:LOCALAPPDATA 'org.openframe.studio'
$target = Join-Path $root 'cotracker-runtime'
$revision = '82e02e8029753ad4ef13cf06be7f4fc5facdda4d'
if ((Test-Path -LiteralPath (Join-Path $target 'source\cotracker\predictor.py')) -and
    (Test-Path -LiteralPath (Join-Path $target 'scaled_offline.pth'))) {
    Write-Host 'CoTracker3 is already installed.'
    exit 0
}
$staging = Join-Path $root ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $staging | Out-Null
try {
    $bundle = Join-Path $staging 'source.zip'
    $weights = Join-Path $staging 'scaled_offline.pth'
    Invoke-WebRequest -UseBasicParsing -Uri "https://codeload.github.com/facebookresearch/co-tracker/zip/$revision" -OutFile $bundle
    Invoke-WebRequest -UseBasicParsing -Uri 'https://huggingface.co/facebook/cotracker3/resolve/main/scaled_offline.pth' -OutFile $weights
    if ((Get-FileHash -LiteralPath $bundle -Algorithm SHA256).Hash -ne '2706DFA5E6B800D56AEE87B952F93C9855DA0FA59C3CD06EF8AC9C03B3B083F9' -or
        (Get-FileHash -LiteralPath $weights -Algorithm SHA256).Hash -ne '2670D4562ED69326DDA775A26E54883925CD11B6FC9B24CB7AA9F8078BCE7834') {
        throw 'CoTracker3 downloads did not match the approved checksums.'
    }
    & tar.exe -xf $bundle -C $staging "co-tracker-$revision/cotracker" "co-tracker-$revision/LICENSE.md"
    if ($LASTEXITCODE -ne 0) { throw 'Could not unpack the CoTracker3 source.' }
    $source = Join-Path $staging "co-tracker-$revision"
    New-Item -ItemType Directory -Path $target -Force | Out-Null
    if (!(Test-Path -LiteralPath (Join-Path $target 'source'))) {
        Move-Item -LiteralPath $source -Destination (Join-Path $target 'source')
    }
    Move-Item -LiteralPath $weights -Destination (Join-Path $target 'scaled_offline.pth') -Force
    Write-Host 'CoTracker3 is ready.'
} finally {
    $insideRoot = (Resolve-Path -LiteralPath $staging).Path.StartsWith(
        (Resolve-Path -LiteralPath $root).Path + '\', [StringComparison]::OrdinalIgnoreCase)
    if ($insideRoot) { Remove-Item -LiteralPath $staging -Recurse -Force }
}
