@echo off
setlocal
set "VISION=%LOCALAPPDATA%\org.openframe.studio\vision-runtime"
if not exist "%VISION%\Scripts\python.exe" (
  py -3.13 -m venv "%VISION%"
  if errorlevel 1 py -3.12 -m venv "%VISION%"
  if errorlevel 1 goto failed
)
"%VISION%\Scripts\python.exe" -m pip install "opencv-contrib-python-headless==4.12.0.88" "onnxruntime==1.32.0"
if errorlevel 1 goto failed
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $model=Join-Path $env:VISION 'rvm_mobilenetv3_fp32.onnx'; $hash='88D4531297118F595BF2FD60F6F566AEC2E559393802D1F436C380F0CBBD2828'; if (!(Test-Path -LiteralPath $model) -or (Get-FileHash -LiteralPath $model -Algorithm SHA256).Hash -ne $hash) { $temp=$model+'.partial'; Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx' -OutFile $temp; if ((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $hash) { throw 'Matting model checksum did not match' }; Move-Item -LiteralPath $temp -Destination $model -Force }"
if errorlevel 1 goto failed
echo OpenFrame local vision is ready.
pause
exit /b 0
:failed
echo Vision setup failed. Install Python 3.12 or 3.13 with the Windows py launcher and try again.
pause
exit /b 1
