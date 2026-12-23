; NSIS installer for NUCLEON (per-user install, no admin rights needed).
; Paths are relative to this script folder. Build from anywhere:
;   makensis /DVERSION=1.0.0 packaging\windows\nucleon.nsi

Unicode True
!ifndef VERSION
!define VERSION "1.0.0"
!endif

Name "Nucleon"
Caption "Nucleon ${VERSION} Setup"
OutFile "..\..\dist\Nucleon-${VERSION}-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\NUCLEON"
RequestExecutionLevel user
Icon "..\..\assets\icon.ico"
UninstallIcon "..\..\assets\icon.ico"

Page directory
Page instfiles
UninstPage instfiles

Section "Nucleon"
  SetOutPath "$INSTDIR"
  File "..\..\target\release\nucleon.exe"
  File "..\..\README.md"
  File "..\..\LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$DESKTOP\Nucleon.lnk" "$INSTDIR\nucleon.exe" "" "$INSTDIR\nucleon.exe" 0
  CreateDirectory "$SMPROGRAMS\Nucleon"
  CreateShortcut "$SMPROGRAMS\Nucleon\Nucleon.lnk" "$INSTDIR\nucleon.exe" "" "$INSTDIR\nucleon.exe" 0
  CreateShortcut "$SMPROGRAMS\Nucleon\Uninstall.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON" "DisplayName" "Nucleon"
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
  Delete "$DESKTOP\Nucleon.lnk"
  Delete "$SMPROGRAMS\Nucleon\Nucleon.lnk"
  Delete "$SMPROGRAMS\Nucleon\Uninstall.lnk"
  RMDir "$SMPROGRAMS\Nucleon"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\NUCLEON"
SectionEnd
