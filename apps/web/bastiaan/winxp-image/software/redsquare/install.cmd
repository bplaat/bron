@echo off
"%~dp0redsquare-setup.exe" /S
if errorlevel 1 echo ERROR RedSquare setup failed> COM1
