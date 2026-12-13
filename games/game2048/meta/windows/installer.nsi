Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!searchparse /file "../../Cargo.toml" 'version = "' VERSION '"'
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\2048"

Name "2048"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES\2048"
BrandingText "2048 ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "2048"
VIAddVersionKey "FileDescription" "2048 Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2014 Gabriele Cirulli, 2025 Bastiaan van der Plaat"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to 2048 Setup"
!define MUI_WELCOMEPAGE_TEXT "Slide the tiles, join the numbers and get to the 2048 tile, offline.$\r$\n$\r$\nSetup will install 2048 for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts."
!define MUI_FINISHPAGE_TITLE "2048 is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\game2048.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start 2048 now"
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    UserInfo::GetAccountType
    Pop $0
    StrCmp $0 "Admin" +3
    MessageBox MB_ICONSTOP "Setup needs administrator rights to install 2048 for everyone who uses this computer." /SD IDOK
    Quit
FunctionEnd

Section "2048 and Start menu shortcut"
    SectionIn RO
    SetShellVarContext all
    SetOutPath "$INSTDIR"
    File /oname=game2048.exe "${APP}"
    ; The MiniBlink engine of its web view, which it loads from its own folder
    File /oname=miniblink.dll "${MINIBLINK}"
    CreateShortcut "$SMPROGRAMS\2048.lnk" "$INSTDIR\game2048.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "2048"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\game2048.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; Reset options on reinstall before applying the new selection.
    Delete "$DESKTOP\2048.lnk"
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\2048.lnk" "$INSTDIR\game2048.exe"
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$DESKTOP\2048.lnk"
    Delete "$SMPROGRAMS\2048.lnk"
    ; A running 2048 goes at the next restart
    Delete /REBOOTOK "$INSTDIR\game2048.exe"
    Delete /REBOOTOK "$INSTDIR\miniblink.dll"
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
