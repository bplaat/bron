Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!searchparse /file "../../Cargo.toml" 'version = "' VERSION '"'
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Reversi"

Name "Reversi"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES\Reversi"
BrandingText "Reversi ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Reversi"
VIAddVersionKey "FileDescription" "Reversi Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Bastiaan van der Plaat"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to Reversi Setup"
!define MUI_WELCOMEPAGE_TEXT "Play Reversi against the computer.$\r$\n$\r$\nSetup will install Reversi for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts."
!define MUI_FINISHPAGE_TITLE "Reversi is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\reversi.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Reversi now"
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
    MessageBox MB_ICONSTOP "Setup needs administrator rights to install Reversi for everyone who uses this computer." /SD IDOK
    Quit
FunctionEnd

Section "Reversi and Start menu shortcut"
    SectionIn RO
    SetShellVarContext all
    SetOutPath "$INSTDIR"
    File /oname=reversi.exe "${APP}"
    CreateShortcut "$SMPROGRAMS\Reversi.lnk" "$INSTDIR\reversi.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Reversi"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\reversi.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; Reset options on reinstall before applying the new selection.
    Delete "$DESKTOP\Reversi.lnk"
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\Reversi.lnk" "$INSTDIR\reversi.exe"
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$DESKTOP\Reversi.lnk"
    Delete "$SMPROGRAMS\Reversi.lnk"
    ; A running Reversi goes at the next restart
    Delete /REBOOTOK "$INSTDIR\reversi.exe"
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
