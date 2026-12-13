Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "MUI2.nsh"
!include "StrFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!define VERSION "1.0.0"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Toolchain"
!define ENVIRONMENT_KEY "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"
!define PROFILES_KEY "Software\Microsoft\Windows NT\CurrentVersion\ProfileList"
${StrStr}
${UnStrRep}

Name "Toolchain"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES\Toolchain"
BrandingText "Toolchain ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Toolchain"
VIAddVersionKey "FileDescription" "Toolchain Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Bastiaan van der Plaat"

!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to Toolchain Setup"
!define MUI_WELCOMEPAGE_TEXT "Build 32-bit Windows programs in C and assembly with TinyCC, NASM, GNU windres and GNU Make, with the headers of Win32, GDI+ and Direct3D.$\r$\n$\r$\nSetup will install the toolchain for everyone who uses this computer and add it to the PATH.$\r$\n$\r$\nClick Next to continue."
!define MUI_FINISHPAGE_TITLE "Toolchain is ready"
!define MUI_FINISHPAGE_TEXT "Open the Toolchain Command Prompt from the Start menu, go to a project in My Projects and run make to build it."
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var DOCUMENTS_NAME

Function .onInit
    UserInfo::GetAccountType
    Pop $0
    StrCmp $0 "Admin" +3
    MessageBox MB_ICONSTOP "Setup needs administrator rights to install the toolchain for everyone who uses this computer." /SD IDOK
    Quit
    ; The documents folder in a profile, renamed since Windows Vista
    ${If} ${AtLeastWinVista}
        StrCpy $DOCUMENTS_NAME "Documents"
    ${Else}
        StrCpy $DOCUMENTS_NAME "My Documents"
    ${EndIf}
FunctionEnd

Section "Toolchain and Start menu command prompt"
    SectionIn RO
    SetShellVarContext all
    SetOutPath "$INSTDIR"
    File /r "${TOOLCHAIN}\*"
    ; With the toolchain on its PATH and in the projects of the user, also where the system PATH is too long to change
    CreateShortcut "$SMPROGRAMS\Toolchain Command Prompt.lnk" "$SYSDIR\cmd.exe" \
        '/k set "PATH=$INSTDIR\bin;%PATH%" & cd /d "%USERPROFILE%\$DOCUMENTS_NAME\My Projects" 2>nul'
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Toolchain"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; The bin folder at the end of the system PATH, once. NSIS strings hold 1024 characters, a longer PATH is left as
    ; it is instead of cut off.
    ReadRegStr $0 HKLM "${ENVIRONMENT_KEY}" "Path"
    StrLen $1 $0
    ${If} $1 >= 1000
        DetailPrint "The system PATH is too long to change, add $INSTDIR\bin to it yourself."
    ${Else}
        ${StrStr} $1 ";$0;" ";$INSTDIR\bin;"
        ${If} $1 == ""
            ${If} $0 != ""
                StrCpy $0 "$0;"
            ${EndIf}
            WriteRegExpandStr HKLM "${ENVIRONMENT_KEY}" "Path" "$0$INSTDIR\bin"
            SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
        ${EndIf}
    ${EndIf}
SectionEnd

Section "Sample projects in your documents"
    SetShellVarContext current
    SetOutPath "$PROFILE\$DOCUMENTS_NAME\My Projects"
    File /r "projects\*"
SectionEnd

Section "Sample projects for new users"
    ; The profile that new users start from, Default User on Windows XP and Default since Windows Vista
    ${If} ${RunningX64}
        SetRegView 64
    ${EndIf}
    ${If} ${AtLeastWinVista}
        ReadRegStr $0 HKLM "${PROFILES_KEY}" "Default"
    ${Else}
        ReadRegStr $0 HKLM "${PROFILES_KEY}" "ProfilesDirectory"
        ReadRegStr $1 HKLM "${PROFILES_KEY}" "DefaultUserProfile"
        StrCpy $0 "$0\$1"
    ${EndIf}
    SetRegView default
    ExpandEnvStrings $0 $0
    SetOutPath "$0\$DOCUMENTS_NAME\My Projects"
    File /r "projects\*"
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    ; The bin folder out of the system PATH, the projects of the users stay
    ReadRegStr $0 HKLM "${ENVIRONMENT_KEY}" "Path"
    StrLen $1 $0
    ${If} $1 < 1000
        ${UnStrRep} $0 ";$0;" ";$INSTDIR\bin;" ";"
        StrCpy $0 $0 "" 1
        StrCpy $0 $0 -1
        WriteRegExpandStr HKLM "${ENVIRONMENT_KEY}" "Path" $0
        SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
    ${EndIf}
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$SMPROGRAMS\Toolchain Command Prompt.lnk"
    RMDir /r "$INSTDIR\bin"
    RMDir /r "$INSTDIR\include"
    RMDir /r "$INSTDIR\sysroot"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"
SectionEnd
