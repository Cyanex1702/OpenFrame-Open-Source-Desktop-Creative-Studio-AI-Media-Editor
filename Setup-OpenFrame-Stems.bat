@echo off
setlocal
set "STEMS=%LOCALAPPDATA%\org.openframe.studio\stems-runtime"
if not exist "%STEMS%\Scripts\python.exe" (
  py -3.13 -m venv "%STEMS%"
  if errorlevel 1 py -3.12 -m venv "%STEMS%"
  if errorlevel 1 goto failed
)
"%STEMS%\Scripts\python.exe" -m pip install --index-url https://download.pytorch.org/whl/cpu "torch==2.8.0+cpu" "torchaudio==2.8.0+cpu"
if errorlevel 1 goto failed
"%STEMS%\Scripts\python.exe" -m pip install "demucs==4.0.1"
if errorlevel 1 goto failed
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $folder=Join-Path $env:STEMS models; New-Item -ItemType Directory -Force $folder | Out-Null; $model=Join-Path $folder '955717e8-8726e21a.th'; $hash='8726E21A993978C7BA086D3872E7608D7D5BFCA646CA4ACA459FFDA844FAA8B4'; if (!(Test-Path -LiteralPath $model) -or (Get-FileHash -LiteralPath $model -Algorithm SHA256).Hash -ne $hash) { $temp=$model+'.partial'; Invoke-WebRequest -UseBasicParsing -Uri 'https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th' -OutFile $temp; if ((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $hash) { throw 'Demucs checksum did not match' }; Move-Item -LiteralPath $temp -Destination $model -Force }"
if errorlevel 1 goto failed
echo OpenFrame stem separation is ready.
pause
exit /b 0
:failed
echo Stem setup failed. Check the error above.
pause
exit /b 1
