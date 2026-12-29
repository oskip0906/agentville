; Compile with absolute PAYLOAD and OUTPUT paths. PAYLOAD is the unpacked ZIP.
Unicode true
RequestExecutionLevel user
SetCompressor zlib
!ifndef VERSION
    !define VERSION "6.1.0"
!endif
!define APPDIR "$LOCALAPPDATA\Programs\AgentVille"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AgentVille"
!define HELPER "codex-app-server-x86_64-pc-windows-msvc.exe"

Name "AgentVille ${VERSION}"
OutFile "${OUTPUT}"
InstallDir "${APPDIR}"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

; Ignore command-line directory overrides for both setup and removal.
Function .onInit
    SetShellVarContext current
    StrCpy $INSTDIR "${APPDIR}"
FunctionEnd

Function un.onInit
    SetShellVarContext current
    StrCpy $INSTDIR "${APPDIR}"
FunctionEnd

Section "AgentVille"
    SetOutPath "$INSTDIR"
    File "${PAYLOAD}/AgentVille.exe"
    File "${PAYLOAD}/${HELPER}"
    File "${PAYLOAD}/THIRD-PARTY-NOTICES.txt"
    !if /FileExists "${PAYLOAD}/WebView2Loader.dll"
        !define GNU_LOADER
        File "${PAYLOAD}/WebView2Loader.dll"
    !endif
    ; Bundles with a single combined notice already include both upstream texts.
    !if /FileExists "${PAYLOAD}/OpenAI-Codex/LICENSE"
        !define SEPARATE_NOTICES
        SetOutPath "$INSTDIR\OpenAI-Codex"
        File "${PAYLOAD}/OpenAI-Codex/LICENSE"
        File "${PAYLOAD}/OpenAI-Codex/NOTICE"
        SetOutPath "$INSTDIR"
    !endif
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortCut "$SMPROGRAMS\AgentVille.lnk" "$INSTDIR\AgentVille.exe"
    WriteRegStr HKCU "${APPKEY}" "DisplayName" "AgentVille"
    WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\AgentVille.exe"
    WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$SMPROGRAMS\AgentVille.lnk"
    DeleteRegKey HKCU "${APPKEY}"
    Delete "$INSTDIR\AgentVille.exe"
    Delete "$INSTDIR\${HELPER}"
    Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
    !ifdef GNU_LOADER
        Delete "$INSTDIR\WebView2Loader.dll"
    !endif
    !ifdef SEPARATE_NOTICES
        Delete "$INSTDIR\OpenAI-Codex\LICENSE"
        Delete "$INSTDIR\OpenAI-Codex\NOTICE"
        RMDir "$INSTDIR\OpenAI-Codex"
    !endif
    Delete "$INSTDIR\Uninstall.exe"
    ; Remove empty directories only. Project data lives separately.
    RMDir "$INSTDIR"
SectionEnd
