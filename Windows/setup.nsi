Unicode true
!include "LogicLib.nsh"
!include "FileFunc.nsh"
Name "BetterShot"
OutFile "target\BetterShot-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\BetterShot"
RequestExecutionLevel user
Icon "BetterShot.ico"
UninstallIcon "BetterShot.ico"
VIProductVersion "0.2.10.0"
VIAddVersionKey "ProductName" "BetterShot"
VIAddVersionKey "FileDescription" "BetterShot Windows Setup"
VIAddVersionKey "LegalCopyright" "Justin Zhou"
VIAddVersionKey "FileVersion" "0.2.10"
Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\BetterShot"
Section
  SetOutPath "$INSTDIR"
  File "target\release\BetterShot.exe"
  File /oname=BetterShot-LICENSE.txt "..\LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall-BetterShot.exe"
  ${GetParameters} $0
  ${GetOptions} $0 "/CHECK" $1
  ${If} ${Errors}
  CreateShortcut "$SMPROGRAMS\BetterShot.lnk" "$INSTDIR\BetterShot.exe"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "BetterShot"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "0.2.10"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Justin Zhou"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\BetterShot.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall-BetterShot.exe"'
  ${EndIf}
SectionEnd
Section "Uninstall"
  Delete "$INSTDIR\BetterShot.exe"
  IfErrors 0 +2
  Abort
  Delete "$INSTDIR\BetterShot-LICENSE.txt"
  Delete "$INSTDIR\Uninstall-BetterShot.exe"
  ${un.GetParameters} $0
  ${un.GetOptions} $0 "/CHECK" $1
  ${If} ${Errors}
  Delete "$SMPROGRAMS\BetterShot.lnk"
  DeleteRegKey HKCU "${UNKEY}"
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "BetterShot"
  ${If} $0 == '"$INSTDIR\BetterShot.exe"'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "BetterShot"
  ${EndIf}
  ${EndIf}
  RMDir "$INSTDIR"
SectionEnd
