Unicode True
!include "MUI2.nsh"
SetCompressor /SOLID lzma
SetCompressorDictSize 64

!ifdef FULL_EDITION
  !define EDITION_NAME "完整版"
  !define OUT_FILE "..\Ocri-Setup-Full.exe"
!else
  !define EDITION_NAME "精简版"
  !define OUT_FILE "..\Ocri-Setup-Lite.exe"
!endif

Name "Ocri ${EDITION_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Ocri"
InstallDirRegKey HKCU "Software\Ocri" "InstallDir"
RequestExecutionLevel user
ShowInstDetails show
ShowUnInstDetails show

!define MUI_ABORTWARNING
!define MUI_ICON "..\crates\ocri-app\assets\app.ico"
!define MUI_UNICON "..\crates\ocri-app\assets\app.ico"
Icon "..\crates\ocri-app\assets\app.ico"
!define MUI_WELCOMEPAGE_TITLE "Ocri ${EDITION_NAME}"
!ifdef FULL_EDITION
  !define MUI_WELCOMEPAGE_TEXT "安装 Ocri 完整版：内置全部离线 OCR 引擎（Tesseract 与 RapidOCR，配合 Windows 系统 OCR 开箱即用），安装后无需在软件内再次下载。"
!else
  !define MUI_WELCOMEPAGE_TEXT "安装 Ocri 精简版：仅包含主程序与 Windows 系统 OCR，Tesseract 与 RapidOCR 离线引擎可在软件内的「设置 → OCR 识别 → 离线 OCR 引擎包」按需下载。"
!endif
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\ocri.exe"
!define MUI_FINISHPAGE_RUN_TEXT "安装完成后立即运行 Ocri"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Ocri 主程序" SecMain
  ; 覆盖安装前先结束后台运行中的 Ocri（关闭窗口会驻留托盘），避免 ocri.exe 占用导致覆盖失败。
  nsExec::ExecToLog 'taskkill /F /IM ocri.exe /T'
  Pop $0
  Sleep 400
  SetOutPath "$INSTDIR"
  File "..\target\release\ocri.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Ocri" "InstallDir" "$INSTDIR"
  CreateShortcut "$DESKTOP\Ocri.lnk" "$INSTDIR\ocri.exe"
  CreateDirectory "$SMPROGRAMS\Ocri"
  CreateShortcut "$SMPROGRAMS\Ocri\Ocri.lnk" "$INSTDIR\ocri.exe"
  CreateShortcut "$SMPROGRAMS\Ocri\卸载 Ocri.lnk" "$INSTDIR\uninstall.exe"
SectionEnd

!ifdef FULL_EDITION
Section "离线 OCR 引擎（Tesseract + RapidOCR）" SecOcrPacks
  ; 完整版：将两个离线引擎包预置到用户配置目录，运行时可直接使用。
  ; 清掉包删除标记，避免刚安装的离线包在下一次启动时被清理。
  Delete "$APPDATA\Ocri\ocr\.delete-tesseract"
  Delete "$APPDATA\Ocri\ocr\.delete-rapidocr"
  SetOutPath "$APPDATA\Ocri\ocr\tesseract"
  File /r "..\ocr-bundled\tesseract\*.*"
  SetOutPath "$APPDATA\Ocri\ocr\rapidocr"
  File /r "..\ocr-bundled\rapidocr\*.*"
  SetOutPath "$INSTDIR"
SectionEnd
!endif

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /IM ocri.exe /T'
  Pop $0
  Sleep 400
  Delete "$INSTDIR\ocri.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\Ocri.lnk"
  Delete "$SMPROGRAMS\Ocri\Ocri.lnk"
  Delete "$SMPROGRAMS\Ocri\卸载 Ocri.lnk"
  RMDir "$SMPROGRAMS\Ocri"
  DeleteRegKey HKCU "Software\Ocri"
SectionEnd
