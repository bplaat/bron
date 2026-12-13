@echo off
"%~dp0toolchain-setup.exe" /S
if errorlevel 1 echo ERROR Toolchain setup failed> COM1
