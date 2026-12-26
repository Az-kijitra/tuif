@echo off
setlocal
set "SCRIPT=%~dp0uninstall.ps1"

if not exist "%SCRIPT%" goto :missing

where pwsh >nul 2>&1
if %errorlevel%==0 goto :use_pwsh
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT%" %*
set "EXIT_CODE=%errorlevel%"
goto :finish

:use_pwsh
pwsh -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT%" %*
set "EXIT_CODE=%errorlevel%"
goto :finish

:missing
echo Error: uninstall.ps1 not found next to uninstall.bat.
set "EXIT_CODE=1"

:finish
set "CMDLINE=%cmdcmdline:"=_%"
if "%CMDLINE:~-3%"=="_ _" pause
exit /b %EXIT_CODE%
