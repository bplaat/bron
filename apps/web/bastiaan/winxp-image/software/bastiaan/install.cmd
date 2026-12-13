@echo off
"%~dp0bastiaan-setup.exe" /S
if errorlevel 1 echo ERROR Bastiaan setup failed> COM1
