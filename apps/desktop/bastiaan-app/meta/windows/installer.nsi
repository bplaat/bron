Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!searchparse /file "../../Cargo.toml" 'version = "' VERSION '"'
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Bastiaan"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "Bastiaan"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES\Bastiaan"
BrandingText "Bastiaan ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Bastiaan"
VIAddVersionKey "FileDescription" "Bastiaan Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Bastiaan van der Plaat"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to Bastiaan Setup"
!define MUI_WELCOMEPAGE_TEXT "Explore Bastiaan van der Plaat's projects, websites and apps from your desktop.$\r$\n$\r$\nSetup will install Bastiaan for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts and startup settings."
!define MUI_FINISHPAGE_TITLE "Bastiaan is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\bastiaan.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Bastiaan now"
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
    MessageBox MB_ICONSTOP "Setup needs administrator rights to install Bastiaan for everyone who uses this computer." /SD IDOK
    Quit
FunctionEnd

Section "Bastiaan and Start menu shortcut"
    SectionIn RO
    SetShellVarContext all
    SetOutPath "$INSTDIR"
    File /oname=bastiaan.exe "${APP}"
    CreateShortcut "$SMPROGRAMS\Bastiaan.lnk" "$INSTDIR\bastiaan.exe"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "Bastiaan"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\bastiaan.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; Reset options on reinstall before applying the new selection.
    Delete "$DESKTOP\Bastiaan.lnk"
    DeleteRegValue HKLM "${RUN_KEY}" "Bastiaan"
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\Bastiaan.lnk" "$INSTDIR\bastiaan.exe"
SectionEnd

Section "Start Bastiaan when Windows starts"
    WriteRegStr HKLM "${RUN_KEY}" "Bastiaan" '"$INSTDIR\bastiaan.exe"'
SectionEnd

Section "Uninstall"
    SetShellVarContext all
    DeleteRegValue HKLM "${RUN_KEY}" "Bastiaan"
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$DESKTOP\Bastiaan.lnk"
    Delete "$SMPROGRAMS\Bastiaan.lnk"
    ; Bastiaan runs from logon, so a running exe goes at the next restart
    Delete /REBOOTOK "$INSTDIR\bastiaan.exe"
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
