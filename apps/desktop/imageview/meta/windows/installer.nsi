Unicode true
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ManifestDPIAware true

!include "FileFunc.nsh"
!include "MUI2.nsh"
!include "WinVer.nsh"
!include "bob.nsh"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ImageView"
!define APP_PATHS_KEY "Software\Microsoft\Windows\CurrentVersion\App Paths\imageview.exe"
!define CAPABILITIES_KEY "Software\ImageView\Capabilities"
!define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved"
!define THUMBNAIL_CLSID "{80982B38-AE66-4D28-952E-410E1858801B}"
!define PREVIEW_CLSID "{1D468AD5-F899-453B-8915-D19CD884DBAD}"
!define PREVIEW_HANDLERS_KEY "Software\Microsoft\Windows\CurrentVersion\PreviewHandlers"
!define OPEN_COMMAND '"$INSTDIR\imageview.exe" "%1"'

Name "ImageView"
OutFile "${OUTPUT}"
InstallDir "${PROGRAM_FILES}\ImageView"
BrandingText "ImageView ${VERSION}"
VIProductVersion "${PRODUCT_VERSION}"
VIAddVersionKey "ProductName" "ImageView"
VIAddVersionKey "FileDescription" "ImageView Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Bastiaan van der Plaat"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to ImageView Setup"
!define MUI_WELCOMEPAGE_TEXT "${DESCRIPTION}.$\r$\n$\r$\nSetup will install ImageView for everyone who uses this computer.$\r$\n$\r$\nClick Next to choose your shortcuts and file types."
!define MUI_FINISHPAGE_TITLE "ImageView is ready"
!define MUI_FINISHPAGE_RUN "$INSTDIR\imageview.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start ImageView now"
!define MUI_COMPONENTSPAGE_NODESC
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Make ImageView the default in Settings"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION OpenDefaultApps
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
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

; Calls MACRO with the extension, icon resource of imageview.exe and type name of every supported format, like the file
; types in AppxManifest.xml
!macro FILE_TYPES MACRO
    !insertmacro ${MACRO} apng 100 "Animated PNG Image"
    !insertmacro ${MACRO} bmp 101 "BMP Image"
    !insertmacro ${MACRO} dib 101 "BMP Image"
    !insertmacro ${MACRO} gif 102 "GIF Image"
    !insertmacro ${MACRO} icns 103 "Apple Icon"
    !insertmacro ${MACRO} ico 104 "Icon"
    !insertmacro ${MACRO} j2c 105 "JPEG 2000 Image"
    !insertmacro ${MACRO} j2k 105 "JPEG 2000 Image"
    !insertmacro ${MACRO} jp2 105 "JPEG 2000 Image"
    !insertmacro ${MACRO} jpc 105 "JPEG 2000 Image"
    !insertmacro ${MACRO} jfif 106 "JPEG Image"
    !insertmacro ${MACRO} jpe 106 "JPEG Image"
    !insertmacro ${MACRO} jpeg 106 "JPEG Image"
    !insertmacro ${MACRO} jpg 106 "JPEG Image"
    !insertmacro ${MACRO} pam 107 "Netpbm Image"
    !insertmacro ${MACRO} pbm 107 "Netpbm Image"
    !insertmacro ${MACRO} pgm 107 "Netpbm Image"
    !insertmacro ${MACRO} pnm 107 "Netpbm Image"
    !insertmacro ${MACRO} ppm 107 "Netpbm Image"
    !insertmacro ${MACRO} png 108 "PNG Image"
    !insertmacro ${MACRO} qoi 109 "QOI Image"
    !insertmacro ${MACRO} svg 110 "SVG Image"
    !insertmacro ${MACRO} svgz 110 "SVG Image"
    !insertmacro ${MACRO} tga 111 "TGA Image"
    !insertmacro ${MACRO} tif 112 "TIFF Image"
    !insertmacro ${MACRO} tiff 112 "TIFF Image"
    !insertmacro ${MACRO} tvg 113 "TinyVG Image"
    !insertmacro ${MACRO} webp 114 "WebP Image"
!macroend

; The ImageView file type of an extension with its icon, type name and thumbnails, and ImageView in its Open With list
!macro REGISTER_TYPE EXT ICON NAME
    WriteRegStr HKCR "ImageView.${EXT}" "" "${NAME}"
    WriteRegStr HKCR "ImageView.${EXT}\DefaultIcon" "" '"$INSTDIR\imageview.exe",-${ICON}'
    WriteRegStr HKCR "ImageView.${EXT}\shell" "" "open"
    WriteRegStr HKCR "ImageView.${EXT}\shell\open\command" "" '${OPEN_COMMAND}'
    WriteRegStr HKCR "ImageView.${EXT}\ShellEx\{BB2E617C-0920-11D1-9A0B-00C04FC2D6C1}" "" "${THUMBNAIL_CLSID}"
    WriteRegStr HKCR "ImageView.${EXT}\ShellEx\{8895B1C6-B41F-4C1C-A562-0D564250836F}" "" "${PREVIEW_CLSID}"
    WriteRegStr HKCR ".${EXT}" "PerceivedType" "image"
    WriteRegStr HKCR ".${EXT}\OpenWithList\imageview.exe" "" ""
    WriteRegStr HKCR "Applications\imageview.exe\SupportedTypes" ".${EXT}" ""
!macroend

; Makes ImageView open an extension, keeping the file type it had for the uninstaller
!macro SET_DEFAULT EXT ICON NAME
    ReadRegStr $0 HKCR ".${EXT}" ""
    WriteRegStr HKCR ".${EXT}" "ImageView.Previous" $0
    WriteRegStr HKCR ".${EXT}" "" "ImageView.${EXT}"
!macroend

; Gives an extension that ImageView opens its previous file type back
!macro RESTORE_DEFAULT EXT ICON NAME
    ReadRegStr $0 HKCR ".${EXT}" ""
    StrCmp $0 "ImageView.${EXT}" 0 +3
    ReadRegStr $1 HKCR ".${EXT}" "ImageView.Previous"
    WriteRegStr HKCR ".${EXT}" "" $1
    DeleteRegValue HKCR ".${EXT}" "ImageView.Previous"
!macroend

!macro UNREGISTER_TYPE EXT ICON NAME
    !insertmacro RESTORE_DEFAULT ${EXT} ${ICON} "${NAME}"
    DeleteRegKey HKCR "ImageView.${EXT}"
    DeleteRegKey HKCR ".${EXT}\OpenWithList\imageview.exe"
!macroend

; Lists an extension under ImageView in Default apps
!macro REGISTER_CAPABILITY EXT ICON NAME
    WriteRegStr HKLM "${CAPABILITIES_KEY}\FileAssociations" ".${EXT}" "ImageView.${EXT}"
!macroend

; A class of the shell extension, which Explorer loads as an approved extension
!macro REGISTER_CLASS CLSID NAME THREADING_MODEL
    WriteRegStr HKCR "CLSID\${CLSID}" "" "${NAME}"
    WriteRegStr HKCR "CLSID\${CLSID}\InprocServer32" "" "$INSTDIR\imageview-shell.dll"
    WriteRegStr HKCR "CLSID\${CLSID}\InprocServer32" "ThreadingModel" "${THREADING_MODEL}"
    WriteRegStr HKLM "${APPROVED_KEY}" "${CLSID}" "${NAME}"
!macroend

!macro UNREGISTER_CLASS CLSID
    DeleteRegKey HKCR "CLSID\${CLSID}"
    DeleteRegValue HKLM "${APPROVED_KEY}" "${CLSID}"
!macroend

Section "ImageView and Start menu shortcut"
    SectionIn RO
    ; With the shell extension, which makes the thumbnails in Explorer
    !insertmacro INSTALL_FILES
    ; With the other accessories on Windows XP and 7, in the list of all apps of the Start menu since Windows 8
    ${If} ${AtLeastWin8}
        CreateShortcut "$SMPROGRAMS\ImageView.lnk" "$INSTDIR\imageview.exe"
    ${Else}
        CreateShortcut "$SMPROGRAMS\Accessories\ImageView.lnk" "$INSTDIR\imageview.exe"
    ${EndIf}
    WriteUninstaller "$INSTDIR\uninstall.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayName" "ImageView"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "Publisher" "Bastiaan van der Plaat"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\imageview.exe"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "NoRepair" 1
    WriteRegStr HKLM "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/bplaat/bron"
    WriteRegStr HKLM "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKLM "${UNINSTALL_KEY}" "EstimatedSize" $0

    !insertmacro NATIVE_REGISTRY_VIEW
    ; The Run dialog: imageview
    WriteRegStr HKLM "${APP_PATHS_KEY}" "" "$INSTDIR\imageview.exe"
    WriteRegStr HKLM "${APP_PATHS_KEY}" "Path" "$INSTDIR"
    ; Default apps since Windows Vista, the only way to become the default since Windows 8
    WriteRegStr HKLM "Software\RegisteredApplications" "ImageView" "${CAPABILITIES_KEY}"
    WriteRegStr HKLM "${CAPABILITIES_KEY}" "ApplicationName" "ImageView"
    WriteRegStr HKLM "${CAPABILITIES_KEY}" "ApplicationDescription" "View images, animations and vector drawings"
    !insertmacro FILE_TYPES REGISTER_CAPABILITY
    ; The preview pane of Explorer since Windows Vista
    WriteRegStr HKLM "${PREVIEW_HANDLERS_KEY}" "${PREVIEW_CLSID}" "ImageView Preview Handler"
    !insertmacro DEFAULT_REGISTRY_VIEW
    ; Open With lists ImageView by its name
    WriteRegStr HKCR "Applications\imageview.exe" "FriendlyAppName" "ImageView"
    WriteRegStr HKCR "Applications\imageview.exe\shell\open\command" "" '${OPEN_COMMAND}'
    ; The thumbnail extractor and the preview handler
    !insertmacro REGISTER_CLASS ${THUMBNAIL_CLSID} "ImageView Thumbnail Provider" "Both"
    !insertmacro REGISTER_CLASS ${PREVIEW_CLSID} "ImageView Preview Handler" "Apartment"
    ; prevhost.exe runs the preview handler, its 32-bit version on 64-bit Windows for a 32-bit library
    WriteRegStr HKCR "CLSID\${PREVIEW_CLSID}" "AppID" "{6D2B5079-2F0B-48DD-AB7F-97CEC514D30B}"
    !ifndef X64
        ${If} ${RunningX64}
            WriteRegStr HKCR "CLSID\${PREVIEW_CLSID}" "AppID" "{534A1E02-D58F-44F0-B58B-36CBED287C7C}"
        ${EndIf}
    !endif
    !insertmacro FILE_TYPES REGISTER_TYPE

    ; Reset options on reinstall before applying the new selection.
    Delete "$DESKTOP\ImageView.lnk"
    !insertmacro FILE_TYPES RESTORE_DEFAULT
SectionEnd

Section "Create a desktop shortcut"
    CreateShortcut "$DESKTOP\ImageView.lnk" "$INSTDIR\imageview.exe"
SectionEnd

; Windows 10 and 11 keep the choice of the user, there ImageView becomes the default of the formats nothing else opens
; and the finish page offers Default apps for the rest
Section "Open images with ImageView by default" SEC_DEFAULT
    !insertmacro FILE_TYPES SET_DEFAULT
SectionEnd

; Explorer picks up the new file types and icons
Section
    System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
SectionEnd

; Default apps only since Windows 10 and with ImageView chosen as the default
Function FinishShow
    ${IfNot} ${AtLeastWin10}
    ${OrIfNot} ${SectionIsSelected} ${SEC_DEFAULT}
        ShowWindow $mui.FinishPage.ShowReadme ${SW_HIDE}
        SendMessage $mui.FinishPage.ShowReadme ${BM_SETCHECK} ${BST_UNCHECKED} 0
    ${EndIf}
FunctionEnd

Function OpenDefaultApps
    ExecShell "open" "ms-settings:defaultapps?registeredAppMachine=ImageView"
FunctionEnd

Section "Uninstall"
    !insertmacro FILE_TYPES UNREGISTER_TYPE
    !insertmacro UNREGISTER_CLASS ${THUMBNAIL_CLSID}
    !insertmacro UNREGISTER_CLASS ${PREVIEW_CLSID}
    DeleteRegKey HKCR "Applications\imageview.exe"
    !insertmacro NATIVE_REGISTRY_VIEW
    DeleteRegKey HKLM "${APP_PATHS_KEY}"
    DeleteRegValue HKLM "Software\RegisteredApplications" "ImageView"
    DeleteRegKey HKLM "Software\ImageView"
    DeleteRegValue HKLM "${PREVIEW_HANDLERS_KEY}" "${PREVIEW_CLSID}"
    !insertmacro DEFAULT_REGISTRY_VIEW
    DeleteRegKey HKLM "${UNINSTALL_KEY}"
    System::Call "shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)"
    Delete "$DESKTOP\ImageView.lnk"
    Delete "$SMPROGRAMS\ImageView.lnk"
    Delete "$SMPROGRAMS\Accessories\ImageView.lnk"
    !insertmacro UNINSTALL_FILES
    Delete "$INSTDIR\uninstall.exe"
    RMDir /REBOOTOK "$INSTDIR"
SectionEnd
