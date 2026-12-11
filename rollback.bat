@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project Kira - Rollback
if not exist backup_prev\previous_revision.txt (echo No previous revision recorded. & pause & exit /b 1)
set /p PREV=<backup_prev\previous_revision.txt
choice /C YN /N /M "Restore revision %PREV%? [Y/N]: "
if errorlevel 2 exit /b 0
git checkout --detach %PREV%
if errorlevel 1 (echo [ERROR] Rollback failed. & pause & exit /b 1)
call build_kira.bat
if errorlevel 1 (echo [ERROR] Rebuild failed. & pause & exit /b 1)
echo [OK] Previous Kira version restored. Run start_kira.vbs.
pause
exit /b 0
