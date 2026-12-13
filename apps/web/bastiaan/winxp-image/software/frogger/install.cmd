@echo off
"%~dp0frogger-setup.exe" /S
if errorlevel 1 echo ERROR Frogger setup failed> COM1
