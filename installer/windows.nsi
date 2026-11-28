Unicode True
!include "MUI2.nsh"
Name "KKMusic Rust"
OutFile "..\dist\KKMusic-Rust-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\KKMusic Rust"
RequestExecutionLevel user
Icon "..\assets\icon.ico"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
Section
  SetOutPath "$INSTDIR"
  File "..\target\release\kkmusic-rust.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\KKMusic Rust.lnk" "$INSTDIR\kkmusic-rust.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\KKMusicRust" "DisplayName" "KKMusic Rust"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\KKMusicRust" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
  Delete "$SMPROGRAMS\KKMusic Rust.lnk"
  Delete "$INSTDIR\kkmusic-rust.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\KKMusicRust"
SectionEnd
