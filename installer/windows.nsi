Unicode true
Name "Apiary"
OutFile "target\release\bundle\nsis\Apiary-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Apiary"
RequestExecutionLevel user
Icon "build\icons\app.ico"
UninstallIcon "build\icons\app.ico"

Section "Install"
  SetOutPath "$INSTDIR"
  File "/oname=apiary.exe" "target\release\apiary.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Apiary"
  CreateShortcut "$SMPROGRAMS\Apiary\Apiary.lnk" "$INSTDIR\apiary.exe"
  WriteRegStr HKCU "Software\Classes\Applications\apiary.exe\shell\open\command" "" '"$INSTDIR\apiary.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.yaml\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\.yml\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\.json\OpenWithProgids" "Apiary.OpenAPI" ""
  WriteRegStr HKCU "Software\Classes\Apiary.OpenAPI\shell\open\command" "" '"$INSTDIR\apiary.exe" "%1"'
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Apiary\Apiary.lnk"
  RMDir "$SMPROGRAMS\Apiary"
  DeleteRegKey HKCU "Software\Classes\Applications\apiary.exe"
  DeleteRegKey HKCU "Software\Classes\Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.yaml\OpenWithProgids" "Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.yml\OpenWithProgids" "Apiary.OpenAPI"
  DeleteRegValue HKCU "Software\Classes\.json\OpenWithProgids" "Apiary.OpenAPI"
  Delete "$INSTDIR\apiary.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd