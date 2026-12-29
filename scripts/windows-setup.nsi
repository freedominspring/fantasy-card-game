; Built by package_windows_setup.sh from the verified Windows portable ZIP.
Target amd64-unicode
RequestExecutionLevel user
SetCompressor zlib
SetDatablockOptimize off
!include "MUI2.nsh"

!define GAME "Fantasy Card Game"
!define EXE "fantasy-card-game.exe"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MelodiumHouse.FantasyCardGame"
Name "${GAME} v${GAME_VERSION}"
OutFile "FantasyCardGame-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Melodium House\${GAME}"
InstallDirRegKey HKCU "${APPKEY}" "InstallLocation"
BrandingText "Melodium House"
ShowInstDetails show
ShowUninstDetails show

!define MUI_WELCOMEPAGE_TEXT "Install ${GAME} for your Windows account. All 1,000 cards are included.$\r$\n$\r$\nClose the game before installing an update. Your saved collection and decks stay in your profile."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Game"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File /r "payload\*"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    WriteRegStr HKCU "${APPKEY}" "DisplayName" "${GAME}"
    WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${GAME_VERSION}"
    WriteRegStr HKCU "${APPKEY}" "Publisher" "Melodium House"
    WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
    SetOutPath "$INSTDIR"
    CreateShortCut "$SMPROGRAMS\${GAME}.lnk" "$INSTDIR\${EXE}"
    CreateShortCut "$DESKTOP\${GAME}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ReadRegStr $0 HKCU "${APPKEY}" "InstallLocation"
    StrCmp $0 "$INSTDIR" +2
    Abort "Run the uninstaller in the registered installation folder."
    SetOutPath "$TEMP"
    Delete "$SMPROGRAMS\${GAME}.lnk"
    Delete "$DESKTOP\${GAME}.lnk"
    !include "remove-files.nsh"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR\assets\cards"
    RMDir "$INSTDIR\assets"
    RMDir "$INSTDIR\data"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${APPKEY}"
SectionEnd
