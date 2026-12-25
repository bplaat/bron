; The setup wizard of an app without its own nsis_script, bob.nsh has the details of the app and its files

Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!include "bob.nsh"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define APP_PATHS_KEY "Software\Microsoft\Windows\CurrentVersion\App Paths\${EXECUTABLE}"

Name "${NAME}"
OutFile "${OUTPUT}"
InstallDir "${PROGRAM_FILES}\${NAME}"
BrandingText "${NAME} ${VERSION}"
VIProductVersion "${PRODUCT_VERSION}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
!ifdef COPYRIGHT
    VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
!endif

!ifdef ICON
    !define MUI_ICON "${ICON}"
    !define MUI_UNICON "${ICON}"
!endif
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to ${NAME} Setup"
!ifdef DESCRIPTION
    !define MUI_WELCOMEPAGE_TEXT "${DESCRIPTION}.$\r$\n$\r$\nSetup will install ${NAME} for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts."
!else
    !define MUI_WELCOMEPAGE_TEXT "Setup will install ${NAME} for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts."
!endif
!define MUI_FINISHPAGE_TITLE "${NAME} is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXECUTABLE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${NAME} now"
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    !insertmacro BOB_INIT
FunctionEnd

Function un.onInit
    !insertmacro BOB_UN_INIT
FunctionEnd

Section "${NAME} and Start menu shortcut"
    SectionIn RO
    !insertmacro INSTALL_FILES
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXECUTABLE}"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    !ifdef PUBLISHER
        WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
    !endif
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXECUTABLE}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    !ifdef URL
        WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "${URL}"
    !endif
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    ; The Run dialog finds the program by its name
    !insertmacro NATIVE_REGISTRY_VIEW
    WriteRegStr HKLM "${APP_PATHS_KEY}" "" "$INSTDIR\${EXECUTABLE}"
    WriteRegStr HKLM "${APP_PATHS_KEY}" "Path" "$INSTDIR"
    !insertmacro DEFAULT_REGISTRY_VIEW

    ; Reset the options on a reinstall before the new choices
    Delete "$DESKTOP\${NAME}.lnk"
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXECUTABLE}"
SectionEnd

Section "Uninstall"
    !insertmacro NATIVE_REGISTRY_VIEW
    DeleteRegKey HKLM "${APP_PATHS_KEY}"
    !insertmacro DEFAULT_REGISTRY_VIEW
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    Delete "$DESKTOP\${NAME}.lnk"
    Delete "$SMPROGRAMS\${NAME}.lnk"
    !insertmacro UNINSTALL_FILES
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
