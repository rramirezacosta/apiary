Unicode true

!ifndef APP_VERSION
  !define APP_VERSION "0.3.0"
!endif
!ifndef BINARY_PATH
  !define BINARY_PATH "target\release\apiary.exe"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "target\release\bundle\nsis\Apiary-Setup.exe"
!endif
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Apiary"

Name "Apiary"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Apiary"
RequestExecutionLevel user
Icon "build\icons\app.ico"
UninstallIcon "build\icons\app.ico"

Section "Install"
  SetOutPath "$INSTDIR"
  File "/oname=apiary.exe" "${BINARY_PATH}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Apiary"
  CreateShortcut "$SMPROGRAMS\Apiary\Apiary.lnk" "$INSTDIR\apiary.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Apiary"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Apiary"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\apiary.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegStr HKCU "Software\Classes\Applications\apiary.exe\shell\open\command" "" '"$INSTDIR\apiary.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.yaml\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\.yml\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\.json\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\Apiary.OpenAPI\shell\open\command" "" '"$INSTDIR\apiary.exe" "%1"'
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Apiary\Apiary.lnk"
  RMDir "$SMPROGRAMS\Apiary"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Classes\Applications\apiary.exe"
  DeleteRegKey HKCU "Software\Classes\Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.yaml\OpenWithProgids" "Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.yml\OpenWithProgids" "Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.json\OpenWithProgids" "Apiary.OpenAPI"
  Delete "$INSTDIR\apiary.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd