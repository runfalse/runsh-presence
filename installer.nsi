Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!ifndef RELEASE_DIR
  !define RELEASE_DIR "target\release"
!endif

!define PRODUCT "RUNSH.PW Rich Presence Studio"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RunshPresence"
!getdllversion "${RELEASE_DIR}\runsh-presence.exe" VER_
!define VERSION "${VER_1}.${VER_2}.${VER_3}"
Name "${PRODUCT}"
OutFile "${RELEASE_DIR}\runsh-presence-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\RunshPresence"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "RUNSH.PW Presence Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "RUNSH.PW"

!define MUI_ICON "assets\runsh.ico"
!define MUI_UNICON "assets\runsh.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "RUNSH.PW Rich Presence Studio  ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Мастер установит или обновит приложение для текущего пользователя.$\r$\n$\r$\nЕсли вы использовали переносную версию, выберите на следующем шаге её папку с config.json. Сохранённые настройки останутся на месте.$\r$\n$\r$\nПеред продолжением закройте приложение через меню в трее."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\runsh-presence.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "--settings"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Требуется 64-разрядная версия Windows." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

!macro RequireClosed
  check:
  FindWindow $0 "RunshPresenceRustTray" "RUNSH.PW"
  StrCmp $0 0 closed
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Закройте RUNSH.PW через значок в трее и нажмите «Повторить»." /SD IDCANCEL IDRETRY check
  SetErrorLevel 1
  Abort
  closed:
!macroend

Section "RUNSH.PW"
  !insertmacro RequireClosed
  SetOutPath "$INSTDIR"
  File "${RELEASE_DIR}\runsh-presence.exe"
  WriteUninstaller "$INSTDIR\uninstall-runsh-presence.exe"
  CreateShortcut "$SMPROGRAMS\RUNSH.PW Presence.lnk" "$INSTDIR\runsh-presence.exe" "--settings"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "RUNSH.PW"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\runsh-presence.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall-runsh-presence.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro RequireClosed
  Delete "$INSTDIR\runsh-presence.exe"
  Delete "$INSTDIR\runsh-presence.exe.runsh-previous"
  Delete "$INSTDIR\uninstall-runsh-presence.exe"
  ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 done
  Delete "$SMPROGRAMS\RUNSH.PW Presence.lnk"
  DeleteRegKey HKCU "${KEY}"
  done:
  RMDir "$INSTDIR"
SectionEnd
