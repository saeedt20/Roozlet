; Installer for one Windows user. It needs no administrator rights.
; scripts/package-windows.py passes VERSION, STAGE, OUTPUT and SIZE.
Unicode true
!include MUI2.nsh
!include x64.nsh
!include WinVer.nsh

Name "Roozlet"
OutFile "${OUTPUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Roozlet"
InstallDirRegKey HKCU "Software\Roozlet" "Folder"
SetCompressor /SOLID lzma
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Roozlet"
VIAddVersionKey "FileDescription" "Roozlet installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Saeed Taheri, MIT license"

!define MUI_ICON "rooz.ico"
!define MUI_UNICON "rooz.ico"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\Roozlet"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\bin\rooz.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "--calendar"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Farsi"

LangString OLD_WINDOWS ${LANG_ENGLISH} "Roozlet needs 64-bit Windows 10 or 11."
LangString OLD_WINDOWS ${LANG_FARSI} "روزلت به ویندوز ۱۰ یا ۱۱ شصت‌وچهاربیتی نیاز دارد."

Function .onInit
    ${IfNot} ${RunningX64}
    ${OrIfNot} ${AtLeastWin10}
        MessageBox MB_ICONSTOP "$(OLD_WINDOWS)" /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

; Only the folders that Roozlet creates. The user could have chosen a folder with other files.
!macro RemoveProgram
    RMDir /r "$INSTDIR\bin"
    RMDir /r "$INSTDIR\etc"
    RMDir /r "$INSTDIR\lib"
    RMDir /r "$INSTDIR\licenses"
    RMDir /r "$INSTDIR\share"
!macroend

Section
    SetShellVarContext current
    ${If} ${FileExists} "$INSTDIR\bin\rooz.exe"
        ExecWait '"$INSTDIR\bin\rooz.exe" --quit'
        !insertmacro RemoveProgram
    ${EndIf}
    SetOutPath "$INSTDIR"
    File /r "${STAGE}/*"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Roozlet.lnk" "$INSTDIR\bin\rooz.exe" "" "$INSTDIR\bin\rooz.exe" 0
    WriteRegStr HKCU "Software\Roozlet" "Folder" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "Roozlet"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\bin\rooz.exe"
    WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Saeed Taheri"
    WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/saeedt20/Roozlet"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" ${SIZE}
    WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

; Notes and settings in %APPDATA%\rooz stay, like on Linux.
Section "Uninstall"
    SetShellVarContext current
    ExecWait '"$INSTDIR\bin\rooz.exe" --quit'
    !insertmacro RemoveProgram
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\Roozlet.lnk"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Roozlet"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Roozlet"
    DeleteRegKey HKCU "${UNINSTALL}"
    DeleteRegKey HKCU "Software\Roozlet"
SectionEnd
