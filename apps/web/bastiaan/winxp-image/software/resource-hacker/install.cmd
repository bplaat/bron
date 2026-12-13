@echo off
cd /d "%~dp0"
if not exist files\ResourceHacker.exe goto :eof
set "TARGET=%ProgramFiles%\Resource Hacker"
if not exist "%TARGET%" mkdir "%TARGET%"
xcopy /e /q /y files "%TARGET%\" >nul
for %%f in (Desktop "Resource Hacker") do (
    cscript //nologo //b "%SystemRoot%\v86\shortcut.vbs" %%f "Resource Hacker" "%TARGET%\ResourceHacker.exe"
)
