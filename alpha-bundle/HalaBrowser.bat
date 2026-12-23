@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Start-HalaBrowser.ps1" %*
set "HALA_EXIT=%errorlevel%"
if errorlevel 1 pause
exit /b %HALA_EXIT%
