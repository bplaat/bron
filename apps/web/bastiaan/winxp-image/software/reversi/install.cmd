@echo off
"%~dp0reversi-setup.exe" /S
if errorlevel 1 echo ERROR Reversi setup failed> COM1
