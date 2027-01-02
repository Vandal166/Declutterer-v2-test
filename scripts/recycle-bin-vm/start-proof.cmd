@echo off
if /I not "%USERNAME%"=="WDAGUtilityAccount" exit /b 1
if not exist "C:\RecycleBinVmInput\run-in-sandbox.ps1" exit /b 1
if not exist "C:\RecycleBinVmOutput" exit /b 1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\RecycleBinVmInput\run-in-sandbox.ps1" > "C:\RecycleBinVmOutput\startup.txt" 2>&1
exit /b %errorlevel%
