@echo off
"%~dp0imageview-setup.exe" /S
if errorlevel 1 echo ERROR ImageView setup failed> COM1
