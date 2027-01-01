@echo off
setlocal DisableDelayedExpansion
if not exist "%~dp0dist\bin\codex.exe" (
    echo CodexE is not built. See docs\codexe.md.
    exit /b 1
)
set "CODEX_HOME=%USERPROFILE%\.codexe"
set "CODEX_SQLITE_HOME=%CODEX_HOME%"
if not exist "%CODEX_HOME%\." (
    mkdir "%CODEX_HOME%" || exit /b 1
)
"%~dp0dist\bin\codex.exe" --enable on_demand_memory --enable cache_first_memory -c check_for_update_on_startup=false %*
exit /b %ERRORLEVEL%
