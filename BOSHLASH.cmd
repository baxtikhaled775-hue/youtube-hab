@echo off
setlocal
cd /d "%~dp0"
set PORT=8899

where python >nul 2>nul
if %errorlevel%==0 (set PY=python) else (set PY=py)

powershell -NoProfile -Command "if (Get-NetTCPConnection -LocalPort %PORT% -State Listen -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }" >nul 2>nul
if errorlevel 1 (
  start "YT-GRID-SERVER" /min cmd /c "%PY% -m http.server %PORT% --bind 127.0.0.1"
  timeout /t 2 /nobreak >nul
)

start "" "http://localhost:%PORT%/multi-youtube.html"
echo YouTube kop ekran ochildi (http://localhost:%PORT%)
echo Server ishlamoqda. Uni to'xtatish uchun SERVERNI-TOXTATISH.cmd ni bajarin.
timeout /t 4 >nul
