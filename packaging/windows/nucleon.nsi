; NSIS installer for NUCLEON (per-user install, no admin rights needed).
; Paths are relative to this script folder. Build from anywhere:
;   makensis /DVERSION=1.0.0 packaging\windows\nucleon.nsi

Unicode True
!ifndef VERSION
!define VERSION "1.0.0"
!endif

Name "NUCLEON"
Caption "NUCLEON ${VERSION} Setup"
OutFile "..\..\dist\NUCLEON-${VERSION}-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\NUCLEON"
RequestExecutionLevel user
Icon "..\..\assets\icon.ico"
UninstallIcon "..\..\assets\icon.ico"

Page directory
Page instfiles
UninstPage instfiles

Section "NUCLEON"
  SetOutPath "$INSTDIR"
  File "..\..\target\release\nucleon.exe"
  File "..\..\README.md"
  File "..\..\LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$DESKTOP\NUCLEON.lnk" "$INSTDIR\nucleon.exe" "" "$INSTDIR\nucleon.exe" 0
  CreateDirectory "$SMPROGRAMS\NUCLEON"
  CreateShortcut "$SMPROGRAMS\NUCLEON\NUCLEON.lnk" "$INSTDIR\nucleon.exe" "" "$INSTDIR\nucleon.exe" 0
  CreateShortcut "$SMPROGRAMS\NUCLEON\Uninstall.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "DisplayName" "NUCLEON"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "Publisher" "naomytocin"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "UninstallString" "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "InstallLocation" "$INSTDIR"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\nucleon.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\NUCLEON.lnk"
  Delete "$SMPROGRAMS\NUCLEON\NUCLEON.lnk"
  Delete "$SMPROGRAMS\NUCLEON\Uninstall.lnk"
  RMDir "$SMPROGRAMS\NUCLEON"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON"
SectionEnd
