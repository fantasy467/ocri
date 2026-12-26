Unicode True
!include "MUI2.nsh"
SetCompressor /SOLID lzma
SetCompressorDictSize 64

Name "Ocri"
OutFile "..\Ocri-Setup.exe"
InstallDir "$LOCALAPPDATA\Ocri"
InstallDirRegKey HKCU "Software\Ocri" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUnInstDetails show

!define MUI_ABORTWARNING
!define MUI_ICON "..\crates\ocri-app\assets\app.ico"
!define MUI_UNICON "..\crates\ocri-app\assets\app.ico"
Icon "..\crates\ocri-app\assets\app.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\ocri.exe"
!define MUI_FINISHPAGE_RUN_TEXT "安装完成后立即运行 Ocri"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Ocri（纯 Rust 版）" SecMain
  ; 覆盖安装前先结束后台运行的旧版本（关闭窗口会驻留托盘），避免 ocri.exe 占用导致覆盖失败。
  nsExec::ExecToLog 'taskkill /F /IM ocri.exe /T'
  Pop $0
  ; 若旧版 Pot RS 仍在运行，也先结束它，避免两个托盘实例争抢同一个全局快捷键。
  nsExec::ExecToLog 'taskkill /F /IM pot.exe /T'
  Pop $0
  Sleep 400
  SetOutPath "$INSTDIR"
  File "..\target\release\ocri.exe"
  ; 清理旧版本随安装包附带的便携 Tesseract（约 95 MB），系统 OCR 仍开箱即用。
  RMDir /r "$INSTDIR\tesseract"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Ocri" "InstallDir" "$INSTDIR"
  CreateShortcut "$DESKTOP\Ocri.lnk" "$INSTDIR\ocri.exe"
  CreateDirectory "$SMPROGRAMS\Ocri"
  CreateShortcut "$SMPROGRAMS\Ocri\Ocri.lnk" "$INSTDIR\ocri.exe"
  CreateShortcut "$SMPROGRAMS\Ocri\卸载 Ocri.lnk" "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM ocri.exe /T'
  Pop $0
  Sleep 400
  Delete "$INSTDIR\ocri.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\tesseract"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\Ocri.lnk"
  Delete "$SMPROGRAMS\Ocri\Ocri.lnk"
  Delete "$SMPROGRAMS\Ocri\卸载 Ocri.lnk"
  RMDir "$SMPROGRAMS\Ocri"
  DeleteRegKey HKCU "Software\Ocri"
SectionEnd
