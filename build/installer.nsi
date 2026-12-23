; Omni Download Manager — per-user installer (no administrator rights needed)
; Build:  makensis -DVERSION=1.2.0 -DSRC="dist/Omni Download Manager" -DOUT=dist/ODM-Setup-1.2.0-x64.exe build/installer.nsi

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
RequestExecutionLevel user
ManifestDPIAware true

!ifndef VERSION
  !define VERSION "1.0.0"
!endif
!ifndef SRC
  !define SRC "../dist/Omni Download Manager"
!endif
!ifndef OUT
  !define OUT "../dist/ODM-Setup-${VERSION}-x64.exe"
!endif

; -DPREVIEW = -DBETA for the version without web pages
!ifdef PREVIEW
  !define BETA
  !define APPNAME "Omni Download Manager Preview"
  !define EXE "ODM-Preview.exe"
  !define DATA "ODM Preview"
  !define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OmniDownloadManagerPreview"
!else
; -DBETA = a test build: it lives next to the real ODM and shares nothing with it
!ifdef BETA
  !define APPNAME "Omni Download Manager Beta"
  !define EXE "ODM-Beta.exe"
  !define DATA "ODM Beta"
  !define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OmniDownloadManagerBeta"
!else
  !define APPNAME "Omni Download Manager"
  !define EXE "ODM.exe"
  !define DATA "ODM"
  !define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OmniDownloadManager"
!endif
!endif
; the version as Windows wants it (only numbers)
!ifndef NUMBERS
  !define NUMBERS "${VERSION}"
!endif

Name "${APPNAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${APPNAME}"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
BrandingText "${APPNAME} ${VERSION}"
VIProductVersion "${NUMBERS}.0"
VIAddVersionKey "ProductName" "${APPNAME}"
VIAddVersionKey "FileDescription" "${APPNAME} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "Omar Chereef"
VIAddVersionKey "LegalCopyright" "© Omar Chereef — MIT License"

!include "MUI2.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "../assets/icon.ico"
!define MUI_UNICON "../assets/icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Install ${APPNAME}"
!define MUI_WELCOMEPAGE_TEXT "Fast multi-connection downloads, smart folders and browser integration.$\r$\n$\r$\nODM installs for your Windows account only, so it doesn't need administrator rights.$\r$\n$\r$\nYour downloads list and settings are kept when you update."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APPNAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  ; close a running ODM so its files can be replaced
  nsExec::Exec 'taskkill /IM "${EXE}" /F'
  Sleep 800
  InitPluginsDir

  ; replace the old program files (user data in %APPDATA%\ODM is untouched)
  RMDir /r "$INSTDIR\resources"
  RMDir /r "$INSTDIR\locales"
  SetOutPath "$INSTDIR"
  File /r "${SRC}\*.*"
  WriteUninstaller "$INSTDIR\Uninstall ODM.exe"

!ifdef WEBVIEW2
  ; Windows 11 and updated Windows 10 already have WebView2, which draws ODM's windows
  StrCpy $0 ""
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  StrCmp $0 "" 0 webview_ready
  ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  StrCmp $0 "" 0 webview_ready
  DetailPrint "Installing Microsoft WebView2..."
  File "/oname=$PLUGINSDIR\webview2.exe" "${WEBVIEW2}"
  ExecWait '"$PLUGINSDIR\webview2.exe" /silent /install'
  webview_ready:
!endif

  ; shortcuts
  CreateShortCut "$SMPROGRAMS\${APPNAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  CreateShortCut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0

  ; Apps & features entry
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Omar Chereef"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/omarchereef/omni-download-manager"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall ODM.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall ODM.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

!ifndef BETA
  ; odm:// links (used by the browser extension's "Open ODM")
  WriteRegStr HKCU "Software\Classes\odm" "" "URL:ODM Protocol"
  WriteRegStr HKCU "Software\Classes\odm" "URL Protocol" ""
  WriteRegStr HKCU "Software\Classes\odm\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\odm\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
!endif

  ; refresh Windows' icon cache so the new icon shows right away
  nsExec::Exec 'ie4uinit.exe -show'
SectionEnd

; after a silent update (/S from ODM's updater) start the new version again
Function .onInstSuccess
  IfSilent 0 +2
  Exec '"$INSTDIR\${EXE}"'
FunctionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /IM "${EXE}" /F'
  Sleep 800
  Delete "$SMPROGRAMS\${APPNAME}.lnk"
  Delete "$DESKTOP\${APPNAME}.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"
!ifndef BETA
  DeleteRegKey HKCU "Software\Classes\odm"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "electron.app.ODM"
!endif
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${DATA}"
  RMDir /r "$INSTDIR"
  ; your downloaded files and %APPDATA%\${DATA} (settings, list) are kept
SectionEnd
