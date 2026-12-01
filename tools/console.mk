# Host commands used by the console Makefiles.
ifeq ($(OS),Windows_NT)
SHELL := cmd.exe
.SHELLFLAGS := /d /c
EXE_SUFFIX := .exe
NULL := NUL
host_path = $(subst /,\,$(1))
mkdir = mkdir "$(call host_path,$(1))"
rmdir = if exist "$(call host_path,$(1))" rmdir /s /q "$(call host_path,$(1))"
remove = if exist "$(call host_path,$(1))" del /q "$(call host_path,$(1))"
chdir = cd /d "$(call host_path,$(1))"
move = move /y "$(call host_path,$(1))" "$(call host_path,$(2))"
else
EXE_SUFFIX :=
NULL := /dev/null
mkdir = mkdir -p "$(1)"
rmdir = rm -rf "$(1)"
remove = rm -f "$(1)"
chdir = cd "$(1)"
move = mv -f "$(1)" "$(2)"
endif
