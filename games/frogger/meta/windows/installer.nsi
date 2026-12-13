Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!searchparse /file "../../Cargo.toml" 'version = "' VERSION '"'
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Frogger"

Name "Frogger"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES\Frogger"
BrandingText "Frogger ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Frogger"
VIAddVersionKey "FileDescription" "Frogger Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Bastiaan van der Plaat"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to Frogger Setup"
!define MUI_WELCOMEPAGE_TEXT "Hop past cars and trucks, ride logs and watch for trains in this voxel crossing game.$\r$\n$\r$\nSetup will install Frogger for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts."
!define MUI_FINISHPAGE_TITLE "Frogger is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\frogger.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Frogger now"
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
    MessageBox MB_ICONSTOP "Setup needs administrator rights to install Frogger for everyone who uses this computer." /SD IDOK
    Quit
FunctionEnd

Section "Frogger and Start menu shortcut"
    SectionIn RO
    SetShellVarContext all
    SetOutPath "$INSTDIR"
    File /oname=frogger.exe "${APP}"
    CreateShortcut "$SMPROGRAMS\Frogger.lnk" "$INSTDIR\frogger.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Frogger"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\frogger.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; Reset options on reinstall before applying the new selection.
    Delete "$DESKTOP\Frogger.lnk"
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\Frogger.lnk" "$INSTDIR\frogger.exe"
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$DESKTOP\Frogger.lnk"
    Delete "$SMPROGRAMS\Frogger.lnk"
    ; A running Frogger goes at the next restart
    Delete /REBOOTOK "$INSTDIR\frogger.exe"
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
