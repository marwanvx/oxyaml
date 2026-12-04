@echo off
rem pwsh puts its own modules on PSModulePath; Windows PowerShell 5.1 then cannot load Get-FileHash.
set "PSModulePath="
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%~dp0launch.ps1"
exit /b %ERRORLEVEL%
