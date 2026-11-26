@echo off
setlocal
set "VISION_PY=%LOCALAPPDATA%\org.openframe.studio\vision-runtime\Scripts\python.exe"
if not exist "%VISION_PY%" (
  call "%~dp0Setup-OpenFrame-Vision.bat"
  if errorlevel 1 exit /b 1
)
"%VISION_PY%" -m pip install "nara_wpe==0.0.11" "scipy==1.17.1"
if errorlevel 1 goto failed
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup-enhancement.ps1"
if errorlevel 1 goto failed
pause
exit /b 0
:failed
echo Enhancement setup failed. Review the message above and try again.
pause
exit /b 1
