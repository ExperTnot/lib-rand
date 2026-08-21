@echo off
setlocal
cd /d "%~dp0"

where py >nul 2>nul
if %errorlevel%==0 (
    set PY=py -3
) else (
    set PY=python
)

if not exist ".venv\Scripts\python.exe" (
    echo Creating virtual environment...
    %PY% -m venv .venv || goto :err
    ".venv\Scripts\python.exe" -m pip install --upgrade pip >nul
    ".venv\Scripts\python.exe" -m pip install -r requirements.txt || goto :err
)

start "" ".venv\Scripts\pythonw.exe" -m librand
exit /b 0

:err
echo Setup failed. Make sure Python 3.10+ is installed and on PATH.
pause
exit /b 1
