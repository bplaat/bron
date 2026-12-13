@echo off
"%~dp0game2048-setup.exe" /S
if errorlevel 1 echo ERROR 2048 setup failed> COM1
