Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define APP "BiliDesk"
!define SOURCE "..\release\BiliDesk-win-x64"
!ifndef UPGRADE_TEST
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\BiliDeskNative"
!define LEGACY_ID "6c53b29d-342f-5b32-b9a6-f94f97f44f73"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!else
!define REGKEY "Software\BiliDeskUpgradeTest\Native"
!define LEGACY_ID "BiliDeskUpgradeTestLegacy"
!define RUNKEY "Software\BiliDeskUpgradeTest\Run"
!endif
!define LEGACY_KEY "Software\${LEGACY_ID}"
!define LEGACY_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${LEGACY_ID}"
!define RUNTIME "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
Name "${APP}"
!ifdef UPGRADE_TEST
OutFile "..\release\test-upgrade.exe"
!else
OutFile "..\release\BiliDesk-${VERSION}-win-x64-Setup.exe"
!endif
InstallDir "$LOCALAPPDATA\Programs\BiliDesk"
AllowRootDirInstall true
Var Prior
Var Legacy
Var PreviousNative
Var OldLink
Var Startup
Var DesktopDir
Var MenuDir
Var LinkIndex
Var LinkName
!ifdef UPGRADE_TEST
SetCompress off
!endif
SetCompressor /SOLID lzma
SetCompressorDictSize 32
CRCCheck force
ManifestDPIAware true
VIProductVersion "${NUMVERSION}"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "BiliDesk Windows x64 Setup"
VIAddVersionKey "LegalCopyright" "BiliDesk contributors"
!define MUI_ICON "..\public\icon.ico"
!define MUI_UNICON "..\public\icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "$(Intro)"
!insertmacro MUI_PAGE_WELCOME
!define MUI_DIRECTORYPAGE_TEXT_TOP "$(FolderHint)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipUpgradeFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\BiliDesk.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

LangString Intro ${LANG_SIMPCHINESE} "将为当前用户安装 BiliDesk ${VERSION}。$\r$\n$\r$\n请先从托盘退出 BiliDesk。安装程序会识别已安装的版本，沿用原目录并保留播放列表和登录信息。"
LangString Intro ${LANG_ENGLISH} "Install BiliDesk ${VERSION} for this user.$\r$\n$\r$\nQuit BiliDesk from the tray first. Setup upgrades recognized installations in place and preserves your playlists and sign-in."
LangString UpgradeError ${LANG_SIMPCHINESE} "未能完成升级准备，请退出 BiliDesk 并检查目录权限和播放列表文件后再试。"
LangString UpgradeError ${LANG_ENGLISH} "Could not prepare the upgrade. Quit BiliDesk and check folder permissions and the library file."
LangString SignIn ${LANG_SIMPCHINESE} "旧版登录已过期或无法迁移。原文件会保留，升级后请重新扫码。"
LangString SignIn ${LANG_ENGLISH} "The old sign-in expired or could not be migrated. Your original data is preserved. Please sign in after upgrading."


LangString Running ${LANG_SIMPCHINESE} "请先从托盘退出 BiliDesk，然后重试。"
LangString Running ${LANG_ENGLISH} "Quit BiliDesk from the tray and retry."
LangString Missing ${LANG_SIMPCHINESE} "请先安装 Microsoft Edge WebView2 运行时，再运行安装程序。是否打开微软下载页？"
LangString Missing ${LANG_ENGLISH} "Install Microsoft Edge WebView2 Runtime first. Open the Microsoft download page?"



LangString FolderHint ${LANG_SIMPCHINESE} "选择盘符或文件夹，安装程序会自动创建 BiliDesk 子目录。若已有同名目录且里面有文件，会自动改用 BiliDesk (2) 等新目录。"
LangString FolderHint ${LANG_ENGLISH} "Choose a drive or folder. Setup creates a BiliDesk folder automatically. If it is already in use, Setup creates BiliDesk (2) or the next available folder."
LangString PathError ${LANG_SIMPCHINESE} "无法在此位置创建安装目录，请选择其他位置。"
LangString PathError ${LANG_ENGLISH} "Cannot create the installation folder at this location. Choose another location."

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Windows x64 required." /SD IDOK
    Abort
  ${EndIf}
  SetRegView 32
  ReadRegStr $0 HKLM "${RUNTIME}" "pv"
  StrCmp $0 "" 0 ready
  ReadRegStr $0 HKCU "${RUNTIME}" "pv"
  StrCmp $0 "" 0 ready
  MessageBox MB_YESNO|MB_ICONEXCLAMATION "$(Missing)" /SD IDNO IDNO missing
  ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/"
  missing:
  Abort
  ready:
  SetRegView 64
  SetShellVarContext current
  StrCpy $DesktopDir "$DESKTOP"
  StrCpy $MenuDir "$SMPROGRAMS"
  ReadRegStr $0 HKCU "${REGKEY}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} ${FileExists} "$0\Uninstall.exe"
  ${AndIf} ${FileExists} "$0\BiliDesk.exe"
  ${AndIf} ${FileExists} "$0\wallpaper.lua"
  ${AndIf} ${FileExists} "$0\mpv\mpv.exe"
    StrCpy $Prior $0
    StrCpy $PreviousNative $0
    StrCpy $INSTDIR $0
    ReadRegDWORD $OldLink HKCU "${REGKEY}" "LinkIndex"
  ${EndIf}
  ; electron-builder stores its directory and uninstall command in separate keys.
  ReadRegStr $0 HKCU "${LEGACY_KEY}" "InstallLocation"
  ReadRegStr $1 HKCU "${LEGACY_UNINSTALL}" "UninstallString"
  ${If} $0 != ""
  ${AndIf} $1 == '"$0\Uninstall BiliDesk.exe" /currentuser'
  ${AndIf} ${FileExists} "$0\Uninstall BiliDesk.exe"
  ${AndIf} ${FileExists} "$0\BiliDesk.exe"
  ${AndIf} ${FileExists} "$0\resources\app.asar"
  ${AndIf} ${FileExists} "$0\icudtl.dat"
    StrCpy $Legacy $0
    StrCpy $Prior $0
    StrCpy $INSTDIR $0
  ${EndIf}
  !ifdef UPGRADE_TEST
    StrCpy $DesktopDir "$INSTDIR\test-desktop"
    StrCpy $MenuDir "$INSTDIR\test-menu"
    CreateDirectory "$DesktopDir"
    CreateDirectory "$MenuDir"
  !endif
FunctionEnd

Function SkipUpgradeFolder
  StrCmp $Prior "" +2
  Abort
FunctionEnd

; The directory page may return a drive root, a parent, or a path already
; ending in BiliDesk. Always resolve to one dedicated folder before SetOutPath.
Function ResolveFolder
  StrCmp $Prior "" fresh
  StrCpy $INSTDIR $Prior
  Return
  fresh:
  StrCpy $0 $INSTDIR 1 -1
  StrCmp $0 ":" 0 +2
  StrCpy $INSTDIR "$INSTDIR\"
  GetFullPathName $3 "$INSTDIR"
  StrCmp $3 "" invalid
  StrCpy $0 $3 1 -1
  StrCmp $0 "\" 0 +2
  StrCpy $3 $3 -1
  ${GetFileName} "$3" $0
  StrCmp $0 "BiliDesk" +2
  StrCpy $3 "$3\BiliDesk"
  StrCpy $4 1
  StrCpy $INSTDIR $3
  check:
    StrLen $0 $INSTDIR
    IntCmp $0 230 invalid 0 invalid
    IfFileExists "$INSTDIR\*.*" enumerate
    IfFileExists "$INSTDIR" occupied create
  enumerate:
    FindFirst $1 $2 "$INSTDIR\*"
  loop:
    StrCmp $2 "" empty
    StrCmp $2 "." next
    StrCmp $2 ".." next
    FindClose $1
  occupied:
    IntOp $4 $4 + 1
    StrCpy $INSTDIR "$3 ($4)"
    Goto check
  next:
    FindNext $1 $2
    Goto loop
  empty:
    FindClose $1
  create:
    ClearErrors
    CreateDirectory "$INSTDIR"
    IfErrors invalid
    Return
  invalid:
    MessageBox MB_OK|MB_ICONSTOP "$(PathError)" /SD IDOK
    Abort
FunctionEnd

; Preserve both links of any earlier installation that shares our product name.
Function ChooseLinks
  ${If} $Legacy != ""
    StrCpy $LinkIndex 1
    Return
  ${EndIf}
  ${If} $Prior != ""
    ClearErrors
    ReadRegDWORD $LinkIndex HKCU "${REGKEY}" "LinkIndex"
    IfErrors migrate
    Return
  migrate:
    Delete "$MenuDir\BiliDesk Rust.lnk"
    Delete "$DesktopDir\BiliDesk Rust.lnk"
  ${EndIf}
  StrCpy $LinkIndex 1
  StrCpy $LinkName "BiliDesk"
  check:
    IfFileExists "$DesktopDir\$LinkName.lnk" occupied
    IfFileExists "$MenuDir\$LinkName.lnk" occupied
    Return
  occupied:
    IntOp $LinkIndex $LinkIndex + 1
    StrCpy $LinkName "BiliDesk ($LinkIndex)"
    Goto check
FunctionEnd

!macro LinkLabel
  StrCpy $LinkName "BiliDesk"
  IntCmp $LinkIndex 1 +2 +2 0
  StrCpy $LinkName "BiliDesk ($LinkIndex)"
!macroend

!macro CheckClosed
  retry:
  IfFileExists "$INSTDIR\BiliDesk.exe" 0 free
  ClearErrors
  FileOpen $0 "$INSTDIR\BiliDesk.exe" a
  IfErrors busy
  FileClose $0
  Goto free
  busy:
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Running)" /SD IDCANCEL IDRETRY retry
  Abort
  free:
!macroend

Function PrepareUpgrade
  ${If} $PreviousNative != ""
  ${AndIf} $PreviousNative != $INSTDIR
    StrCpy $INSTDIR $PreviousNative
    !insertmacro CheckClosed
    StrCpy $INSTDIR $Prior
  ${EndIf}
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "${SOURCE}\BiliDesk.exe"
  !ifndef UPGRADE_TEST
    ; Use the old runtime's safeStorage only for the first migration. The
    ; helper receives no paths or credentials from the command line.
    ${If} $Legacy != ""
    ${AndIfNot} ${FileExists} "$APPDATA\BiliDesk Native\library.json"
    ${AndIfNot} ${FileExists} "$APPDATA\BiliDesk Native\account.enc"
    ${AndIf} ${FileExists} "$APPDATA\BiliDesk\account.enc"
      SetOutPath "$PLUGINSDIR\legacy\resources\app"
      File /oname=package.json "migrate-package.json"
      File "migrate-session.cjs"
      SetOutPath "$PLUGINSDIR\legacy"
      CopyFiles /SILENT "$Legacy\BiliDesk.exe" "$OUTDIR"
      CopyFiles /SILENT "$Legacy\*.dll" "$OUTDIR"
      CopyFiles /SILENT "$Legacy\*.pak" "$OUTDIR"
      CopyFiles /SILENT "$Legacy\*.bin" "$OUTDIR"
      CopyFiles /SILENT "$Legacy\icudtl.dat" "$OUTDIR"
      CreateDirectory "$OUTDIR\locales"
      CopyFiles /SILENT "$Legacy\locales\*.pak" "$OUTDIR\locales"
      ClearErrors
      ExecWait '"$OUTDIR\BiliDesk.exe" --disable-gpu' $0
      ${If} ${Errors}
      ${OrIf} $0 != 0
        MessageBox MB_ICONINFORMATION|MB_OK "$(SignIn)" /SD IDOK
      ${EndIf}
    ${EndIf}
    SetOutPath "$PLUGINSDIR"
    ClearErrors
    ExecWait '"$PLUGINSDIR\BiliDesk.exe" --prepare-upgrade' $Startup
    IfErrors failed
    StrCmp $Startup 0 done
    StrCmp $Startup 10 done
    failed:
      MessageBox MB_ICONSTOP|MB_OK "$(UpgradeError)" /SD IDOK
      Abort
    done:
  !else
    StrCpy $Startup 0
  !endif
FunctionEnd

!macro RemoveNativeFiles DIR
  Delete "${DIR}\BiliDesk.exe"
  Delete "${DIR}\wallpaper.lua"
  Delete "${DIR}\tile.glsl"
  Delete "${DIR}\native.md"
  Delete "${DIR}\LICENSE"
  Delete "${DIR}\NOTICE"
  Delete "${DIR}\THIRD_PARTY_NOTICES.txt"
  Delete "${DIR}\mpv\mpv.exe"
  Delete "${DIR}\mpv\ffmpeg.exe"
  Delete "${DIR}\mpv\d3dcompiler_43.dll"
  RMDir "${DIR}\mpv"
  Delete "${DIR}\Uninstall.exe"
  RMDir "${DIR}"
!macroend

Function FinishUpgrade
  ${If} $Legacy != ""
    !include "legacy-files.nsh"
    Delete "$Legacy\Uninstall BiliDesk.exe"
    DeleteRegKey HKCU "${LEGACY_UNINSTALL}"
    DeleteRegKey HKCU "${LEGACY_KEY}"
    ReadRegStr $0 HKCU "${RUNKEY}" "electron.app.BiliDesk"
    ${If} $0 == '"$Legacy\BiliDesk.exe" --hidden'
      DeleteRegValue HKCU "${RUNKEY}" "electron.app.BiliDesk"
    ${EndIf}
  ${EndIf}
  ${If} $PreviousNative != ""
  ${AndIf} $PreviousNative != $INSTDIR
    ${If} $OldLink > 1
      Delete "$DesktopDir\BiliDesk ($OldLink).lnk"
      Delete "$MenuDir\BiliDesk ($OldLink).lnk"
    ${EndIf}
    !insertmacro RemoveNativeFiles "$PreviousNative"
  ${EndIf}
  ${If} $Startup == 10
    WriteRegStr HKCU "${RUNKEY}" "BiliDeskNative" '"$INSTDIR\BiliDesk.exe" --hidden'
  ${Else}
    ReadRegStr $0 HKCU "${RUNKEY}" "BiliDeskNative"
    ${If} $0 == '"$PreviousNative\BiliDesk.exe" --hidden'
      DeleteRegValue HKCU "${RUNKEY}" "BiliDeskNative"
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "BiliDesk"
  Call ResolveFolder
  !insertmacro CheckClosed
  SetShellVarContext current
  ${If} $Prior != ""
    Call PrepareUpgrade
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "${SOURCE}\tile.glsl"
  File "${SOURCE}\wallpaper.lua"
  File "${SOURCE}\native.md"
  File "${SOURCE}\LICENSE"
  File "${SOURCE}\NOTICE"
  File "${SOURCE}\THIRD_PARTY_NOTICES.txt"
  SetOutPath "$INSTDIR\mpv"
  File "${SOURCE}\mpv\mpv.exe"
  File "${SOURCE}\mpv\ffmpeg.exe"
  ; The new mpv build uses the system D3D compiler.
  Delete "$INSTDIR\mpv\d3dcompiler_43.dll"
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${SOURCE}\BiliDesk.exe"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  Call ChooseLinks
  !insertmacro LinkLabel
  ClearErrors
  WriteRegDWORD HKCU "${REGKEY}" "LinkIndex" $LinkIndex
  CreateShortcut "$MenuDir\$LinkName.lnk" "$INSTDIR\BiliDesk.exe"
  CreateShortcut "$DesktopDir\$LinkName.lnk" "$INSTDIR\BiliDesk.exe"
  WriteRegStr HKCU "${REGKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REGKEY}" "Publisher" "BiliDesk contributors"
  WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\BiliDesk.exe"
  WriteRegStr HKCU "${REGKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${REGKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
  IfErrors failed
  ${If} $Prior != ""
    Call FinishUpgrade
  ${EndIf}
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${REGKEY}" "EstimatedSize" $0
  Goto done
  failed:
    MessageBox MB_ICONSTOP|MB_OK "$(UpgradeError)" /SD IDOK
    Abort
  done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  SetShellVarContext current
  ReadRegStr $1 HKCU "${REGKEY}" "InstallLocation"
  StrCmp $1 "$INSTDIR" +2
  Abort
  !insertmacro CheckClosed
  ReadRegStr $1 HKCU "${RUNKEY}" "BiliDeskNative"
  ${If} $1 == '"$INSTDIR\BiliDesk.exe" --hidden'
    DeleteRegValue HKCU "${RUNKEY}" "BiliDeskNative"
  ${EndIf}
  ClearErrors
  ReadRegDWORD $LinkIndex HKCU "${REGKEY}" "LinkIndex"
  ${IfNot} ${Errors}
    !insertmacro LinkLabel
    !ifndef UPGRADE_TEST
      Delete "$SMPROGRAMS\$LinkName.lnk"
      Delete "$DESKTOP\$LinkName.lnk"
    !else
      Delete "$INSTDIR\test-menu\$LinkName.lnk"
      Delete "$INSTDIR\test-desktop\$LinkName.lnk"
      RMDir "$INSTDIR\test-menu"
      RMDir "$INSTDIR\test-desktop"
    !endif
  ${EndIf}
  !insertmacro RemoveNativeFiles "$INSTDIR"
  DeleteRegKey HKCU "${REGKEY}"
SectionEnd
