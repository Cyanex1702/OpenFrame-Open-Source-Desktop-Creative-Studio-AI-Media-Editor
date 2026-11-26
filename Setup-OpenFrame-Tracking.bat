@echo off
setlocal
set "TRACKING_PY=%LOCALAPPDATA%\org.openframe.studio\stems-runtime\Scripts\python.exe"
if not exist "%TRACKING_PY%" (
  py -3.13 -m venv "%LOCALAPPDATA%\org.openframe.studio\stems-runtime"
  if errorlevel 1 py -3.12 -m venv "%LOCALAPPDATA%\org.openframe.studio\stems-runtime"
  if errorlevel 1 goto failed
)
"%TRACKING_PY%" -m pip install --index-url https://download.pytorch.org/whl/cpu "torch==2.8.0+cpu"
if errorlevel 1 goto failed
"%TRACKING_PY%" -m pip install "numpy==2.2.6"
if errorlevel 1 goto failed
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup-tracking.ps1"
if errorlevel 1 goto failed
pause
exit /b 0
:failed
echo CoTracker3 setup failed. Install Python 3.12 or 3.13 with the Windows py launcher and review the error above.
pause
exit /b 1
