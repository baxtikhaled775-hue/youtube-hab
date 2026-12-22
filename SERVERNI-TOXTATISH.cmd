@echo off
powershell -NoProfile -Command "$c = Get-NetTCPConnection -LocalPort 8899 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1; if ($c) { Stop-Process -Id $c.OwningProcess -Force; Write-Host 'Server toxtatildi' } else { Write-Host 'Server topilmadi (allaqachon toxtagan)' }"
timeout /t 3 >nul
