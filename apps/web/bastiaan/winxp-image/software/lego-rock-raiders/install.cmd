@echo off
rem LEGO Rock Raiders: the files are already on C: (see Makefile), the registry and shortcuts like its setup
regedit /s "%~dp0install.reg"
set "GAME=%ProgramFiles%\LEGO Media\Games\Rock Raiders"
set "MENU=LEGO Media\LEGO Rock Raiders"
for %%f in (Desktop "%MENU%") do (
    cscript //nologo //b "%SystemRoot%\v86\shortcut.vbs" %%f "LEGO Rock Raiders" "%GAME%\LegoRR.exe"
)
cscript //nologo //b "%SystemRoot%\v86\shortcut.vbs" "%MENU%" "Readme" "%GAME%\Readme.txt"
cscript //nologo //b "%SystemRoot%\v86\shortcut.vbs" "%MENU%" "Video Card Selector" "%GAME%\CLGen.exe"
