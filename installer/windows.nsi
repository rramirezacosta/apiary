Unicode true
Name "Apiary"
OutFile "target\release\bundle\nsis\Apiary-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Apiary"
RequestExecutionLevel user

Section "Install"
  SetOutPath "$INSTDIR"
  File "/oname=apiary.exe" "target\release\apiary.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Apiary"
  CreateShortcut "$SMPROGRAMS\Apiary\Apiary.lnk" "$INSTDIR\apiary.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Apiary\Apiary.lnk"
  RMDir "$SMPROGRAMS\Apiary"
  Delete "$INSTDIR\apiary.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd