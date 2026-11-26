$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$runtime = Join-Path $env:LOCALAPPDATA 'org.openframe.studio\enhancement-runtime'
New-Item -ItemType Directory -Force -Path $runtime | Out-Null

function Install-Provider($name, $url, $sha256, $executable, $members) {
    $destination = Join-Path $runtime $name
    if (Test-Path -LiteralPath (Join-Path $destination $executable) -PathType Leaf) {
        Write-Host "$name is already installed."
        return
    }
    $staging = Join-Path $runtime ([guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path $staging | Out-Null
    try {
        $package = Join-Path $staging 'download'
        Write-Host "Downloading $name..."
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $package
        if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash -ne $sha256) {
            throw "$name download checksum did not match."
        }
        if ($members.Count -eq 0) {
            Move-Item -LiteralPath $package -Destination (Join-Path $staging $executable)
            $install = Join-Path $staging 'provider'
            New-Item -ItemType Directory -Path $install | Out-Null
            Move-Item -LiteralPath (Join-Path $staging $executable) -Destination $install
        } else {
            & tar.exe -xf $package -C $staging @members
            if ($LASTEXITCODE -ne 0) { throw "Could not unpack $name." }
            $install = if ($name -eq 'rife') {
                Join-Path $staging 'rife-ncnn-vulkan-20221029-windows'
            } else {
                $folder = Join-Path $staging 'provider'
                New-Item -ItemType Directory -Path $folder | Out-Null
                foreach ($entry in @('models', $executable, 'vcomp140.dll')) {
                    Move-Item -LiteralPath (Join-Path $staging $entry) -Destination $folder
                }
                $folder
            }
        }
        if (!(Test-Path -LiteralPath (Join-Path $install $executable) -PathType Leaf)) {
            throw "$name package did not contain the expected executable."
        }
        if (Test-Path -LiteralPath $destination) {
            if (Test-Path -LiteralPath (Join-Path $destination $executable) -PathType Leaf) { return }
            throw "An incomplete install exists at $destination. Rename that folder and run setup again."
        }
        Move-Item -LiteralPath $install -Destination $destination
    } finally {
        $insideRuntime = (Resolve-Path -LiteralPath $staging).Path.StartsWith(
            (Resolve-Path -LiteralPath $runtime).Path + '\', [StringComparison]::OrdinalIgnoreCase)
        if ($insideRuntime) { Remove-Item -LiteralPath $staging -Recurse -Force }
    }
}

Install-Provider 'deepfilter' 'https://github.com/Rikorose/DeepFilterNet/releases/download/v0.5.6/deep-filter-0.5.6-x86_64-pc-windows-msvc.exe' '75E11FA16445F560CB6B021521DDB89E89270D13B83089705D98776F58FD7915' 'deep-filter.exe' @()
Install-Provider 'esrgan' 'https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip' 'ABC02804E17982A3BE33675E4D471E91EA374E65B70167ABC09E31ACB412802D' 'realesrgan-ncnn-vulkan.exe' @('realesrgan-ncnn-vulkan.exe','vcomp140.dll','models/realesrgan-x4plus.bin','models/realesrgan-x4plus.param')
$prefix = 'rife-ncnn-vulkan-20221029-windows'
Install-Provider 'rife' 'https://github.com/nihui/rife-ncnn-vulkan/releases/download/20221029/rife-ncnn-vulkan-20221029-windows.zip' 'D8E4D772D26CD8006EF0AD0BC82EB191B53C68677D1AE2F42506D74CBBBEA606' 'rife-ncnn-vulkan.exe' @("$prefix/rife-ncnn-vulkan.exe","$prefix/LICENSE","$prefix/rife-v4.6/flownet.bin","$prefix/rife-v4.6/flownet.param")
Write-Host 'Local enhancement models are ready.'
