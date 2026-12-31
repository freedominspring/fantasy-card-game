; Per-user Windows x64 installer, built by package_windows_setup.sh.
Unicode true
Target amd64-unicode
RequestExecutionLevel user
SetCompressor zlib
SetDatablockOptimize off
ManifestDPIAware true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"
!include "WordFunc.nsh"
!include "StrFunc.nsh"
${StrRep}

!define GAME "Fantasy Card Game"
!define EXE "fantasy-card-game.exe"
!define BASE "$LOCALAPPDATA\Programs\Melodium House"
!define MAINKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\MelodiumHouse.FantasyCardGame"
!define OTHERKEY "${MAINKEY}.Second"
!define OTHER "${GAME} (Second Copy)"
!define SITE "https://github.com/freedominspring/fantasy-card-game"
!define ARCHIVE "Source Code\FantasyCardGame-source.zip"
Name "${GAME} v${GAME_VERSION}"
OutFile "FantasyCardGame-Setup.exe"
InstallDir "${BASE}\${GAME}"
BrandingText "Melodium House   |   v${GAME_VERSION}"
ShowInstDetails show
ShowUninstDetails show
VIProductVersion "${PRODUCT_VERSION}"
VIAddVersionKey "ProductName" "${GAME}"
VIAddVersionKey "CompanyName" "Melodium House"
VIAddVersionKey "FileDescription" "${GAME} Setup"
VIAddVersionKey "FileVersion" "${GAME_VERSION}"
VIAddVersionKey "ProductVersion" "${GAME_VERSION}"
VIAddVersionKey "LegalCopyright" "Melodium House"

Var appKey
Var otherKey
Var displayName
Var slot
Var mode
Var installed
Var version
Var params
Var newPath
Var copyList
Var installBtn
Var repairBtn
Var removeBtn
Var locationLabel
Var statusLabel
Var lastSlot
Var guard
Var newerVersion
Var verb

!define MUI_ICON "setup.ico"
!define MUI_UNICON "setup.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "wizard.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "wizard.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Fantasy Card Game$\r$\nSetup   v${GAME_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Install the game or manage an existing copy for your Windows account.$\r$\n$\r$\nAll 1,000 illustrated cards are included for offline play. You can also install the source code and choose your shortcuts.$\r$\n$\r$\nClose the game before continuing. Setup keeps your saved decks and collection."
!insertmacro MUI_PAGE_WELCOME
Page custom ChooseAction ActionLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipOptions
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_COMPONENTSPAGE_TEXT_TOP "Choose what to install for $displayName. Clearing a box removes that component. Saved games stay separate."
!insertmacro MUI_PAGE_COMPONENTS
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckFolder
!insertmacro MUI_PAGE_DIRECTORY
Page custom ConfirmAction
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE FinishPre
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Play $displayName"
!define MUI_FINISHPAGE_LINK "View releases and updates"
!define MUI_FINISHPAGE_LINK_LOCATION "${SITE}/releases"
!define MUI_FINISHPAGE_TEXT "$displayName is ready to play.$\r$\n$\r$\nTo change features or repair this copy, open Installed apps in Windows Settings and choose Modify."
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Remove $displayName and its installed components? Your profile, saved decks and any other copy will remain."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

!macro Fail message
    MessageBox MB_ICONSTOP|MB_OK "${message}" /SD IDOK
    SetErrorLevel 2
    Quit
!macroend

; Never follow an arbitrary uninstall command from the registry. Match the
; registered path and delete only files we packaged, even in a custom folder.
!macro RemoveGame
    ReadRegStr $0 HKCU "$appKey" "InstallLocation"
    ${If} $0 == ""
    ${OrIf} $0 != $INSTDIR
        !insertmacro Fail "Run Setup again from the registered installation."
    ${EndIf}
    SetOutPath "$TEMP"
    ClearErrors
    Delete "$INSTDIR\${EXE}"
    ${If} ${Errors}
        !insertmacro Fail "Close the game and retry. The game file is in use."
    ${EndIf}
    Delete "$SMPROGRAMS\$displayName.lnk"
    Delete "$DESKTOP\$displayName.lnk"
    !include "remove-files.nsh"
    ReadRegDWORD $0 HKCU "$appKey" "Source"
    ${If} $0 == 1
        Delete "$INSTDIR\${ARCHIVE}"
        RMDir "$INSTDIR\Source Code"
    ${EndIf}
    ${If} $appKey == "${OTHERKEY}"
        Delete "$INSTDIR\second-copy.flag"
    ${EndIf}
    Delete "$INSTDIR\Maintenance.exe"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR\assets\cards"
    RMDir "$INSTDIR\assets"
    RMDir "$INSTDIR\data"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "$appKey"
!macroend

Section "Game, maintenance tools and 1,000 cards" CoreFiles
    SectionIn RO
    AddSize 65536
    ${If} $mode == "uninstall"
        !insertmacro RemoveGame
        Goto done
    ${EndIf}
    Call CheckTarget
    SetOutPath "$INSTDIR"
    ; The second executable must always start with its own save location.
    ${If} $slot == 1
        ClearErrors
        FileOpen $0 "$INSTDIR\second-copy.flag" w
        ${If} ${Errors}
            !insertmacro Fail "Unable to create the second copy marker."
        ${EndIf}
        FileClose $0
    ${EndIf}
    SetOverwrite on
    File /r "payload\*"
    ${If} $EXEPATH != "$INSTDIR\Maintenance.exe"
        ClearErrors
        CopyFiles /SILENT "$EXEPATH" "$INSTDIR\Maintenance.exe"
        ${If} ${Errors}
            !insertmacro Fail "Cannot save the maintenance tools. Close any other Setup window and retry."
        ${EndIf}
    ${EndIf}
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    done:
SectionEnd

Section /o "Source code archive" Source
    ${If} $mode != "uninstall"
        SetOutPath "$INSTDIR\Source Code"
        File "/oname=FantasyCardGame-source.zip" "source.zip"
    ${EndIf}
SectionEnd

Section "Desktop shortcut" Desktop
    ${If} $mode != "uninstall"
        SetOutPath "$INSTDIR"
        CreateShortCut "$DESKTOP\$displayName.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
    ${EndIf}
SectionEnd

Section "Start menu shortcut" StartMenu
    ${If} $mode != "uninstall"
        SetOutPath "$INSTDIR"
        CreateShortCut "$SMPROGRAMS\$displayName.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
    ${EndIf}
SectionEnd

Section -Register
    ${If} $mode == "uninstall"
        Goto registered
    ${EndIf}
    SetOutPath "$INSTDIR"
    WriteRegStr HKCU "$appKey" "DisplayName" "$displayName"
    WriteRegStr HKCU "$appKey" "DisplayVersion" "${GAME_VERSION}"
    WriteRegStr HKCU "$appKey" "Publisher" "Melodium House"
    WriteRegStr HKCU "$appKey" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "$appKey" "DisplayIcon" "$INSTDIR\${EXE}"
    WriteRegStr HKCU "$appKey" "URLInfoAbout" "${SITE}"
    WriteRegStr HKCU "$appKey" "URLUpdateInfo" "${SITE}/releases"
    WriteRegStr HKCU "$appKey" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "$appKey" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegStr HKCU "$appKey" "ModifyPath" '"$INSTDIR\Maintenance.exe"'
    WriteRegDWORD HKCU "$appKey" "NoModify" 0
    WriteRegDWORD HKCU "$appKey" "NoRepair" 0
    ${If} ${SectionIsSelected} ${Source}
        WriteRegDWORD HKCU "$appKey" "Source" 1
    ${Else}
        ReadRegDWORD $0 HKCU "$appKey" "Source"
        ${If} $0 == 1
            Delete "$INSTDIR\${ARCHIVE}"
            RMDir "$INSTDIR\Source Code"
        ${EndIf}
        WriteRegDWORD HKCU "$appKey" "Source" 0
    ${EndIf}
    ${If} ${SectionIsSelected} ${Desktop}
        WriteRegDWORD HKCU "$appKey" "Desktop" 1
    ${Else}
        Delete "$DESKTOP\$displayName.lnk"
        WriteRegDWORD HKCU "$appKey" "Desktop" 0
    ${EndIf}
    ${If} ${SectionIsSelected} ${StartMenu}
        WriteRegDWORD HKCU "$appKey" "StartMenu" 1
    ${Else}
        Delete "$SMPROGRAMS\$displayName.lnk"
        WriteRegDWORD HKCU "$appKey" "StartMenu" 0
    ${EndIf}
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "$appKey" "EstimatedSize" $0
    registered:
SectionEnd

Section "Uninstall"
    !insertmacro RemoveGame
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${CoreFiles} "The offline game, all card illustrations and a local copy of Setup for repair or changes."
    !insertmacro MUI_DESCRIPTION_TEXT ${Source} "Adds Source Code\FantasyCardGame-source.zip. Extract it to your own folder before editing."
    !insertmacro MUI_DESCRIPTION_TEXT ${Desktop} "Add a shortcut to this copy on your desktop."
    !insertmacro MUI_DESCRIPTION_TEXT ${StartMenu} "Launch this copy from the Windows Start menu."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Set up the current target before reading choices. Existing installations
; keep their original directory and shortcut preferences, including on /S.
Function ResolveCopy
    ${If} $slot == 1
        StrCpy $appKey "${OTHERKEY}"
        StrCpy $otherKey "${MAINKEY}"
        StrCpy $displayName "${OTHER}"
    ${Else}
        StrCpy $appKey "${MAINKEY}"
        StrCpy $otherKey "${OTHERKEY}"
        StrCpy $displayName "${GAME}"
    ${EndIf}
    ReadRegStr $installed HKCU "$appKey" "InstallLocation"
    ReadRegStr $version HKCU "$appKey" "DisplayVersion"
    StrCpy $newerVersion 0
    ${If} $installed != ""
        StrCpy $INSTDIR $installed
        ${StrRep} $0 "$version" "-build." "."
        ${VersionCompare} "$0" "${PRODUCT_VERSION}" $newerVersion
        StrCpy $verb "Upgrade to v${GAME_VERSION}"
        ${If} $version == "${GAME_VERSION}"
            StrCpy $verb "Change installed features"
        ${EndIf}
    ${Else}
        StrCpy $INSTDIR "${BASE}\$displayName"
        ${If} $newPath != ""
            StrCpy $INSTDIR $newPath
        ${EndIf}
        StrCpy $verb "Install $displayName"
    ${EndIf}
FunctionEnd

!macro Component id name default
    ClearErrors
    ReadRegDWORD $0 HKCU "$appKey" "${id}"
    ${If} ${Errors}
        StrCpy $0 ${default}
    ${EndIf}
    ${If} $mode != "repair"
        ClearErrors
        ${GetOptions} $params "/${name}" $1
        ${IfNot} ${Errors}
            StrCpy $0 1
        ${EndIf}
        ClearErrors
        ${GetOptions} $params "/NO${name}" $1
        ${IfNot} ${Errors}
            StrCpy $0 0
        ${EndIf}
    ${EndIf}
    ${If} $0 == 1
        !insertmacro SelectSection ${${id}}
    ${Else}
        !insertmacro UnselectSection ${${id}}
    ${EndIf}
!macroend

Function SetOptions
    !insertmacro Component Source SOURCE 0
    !insertmacro Component Desktop DESKTOP 1
    !insertmacro Component StartMenu STARTMENU 1
FunctionEnd

!macro ReadMode flag action
    ClearErrors
    ${GetOptions} $params "/${flag}" $0
    ${IfNot} ${Errors}
        StrCpy $mode "${action}"
    ${EndIf}
!macroend

Function .onInit
    SetShellVarContext current
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\MelodiumHouse.FantasyCardGame.Setup") p .r0 ?e'
    Pop $1
    StrCpy $guard $0
    ${If} $1 == 183
        !insertmacro Fail "Another copy of Setup is running. Close it and try again."
    ${EndIf}
    ${GetParameters} $params
    StrCpy $slot 0
    StrCpy $mode "install"
    StrCpy $lastSlot -1
    ${If} $INSTDIR != "${BASE}\${GAME}"
        StrCpy $newPath $INSTDIR
    ${EndIf}
    ReadRegStr $0 HKCU "${OTHERKEY}" "InstallLocation"
    ${If} $EXEPATH == "$0\Maintenance.exe"
        StrCpy $slot 1
    ${EndIf}
    ClearErrors
    ${GetOptions} $params "/SECOND" $0
    ${IfNot} ${Errors}
        StrCpy $slot 1
    ${EndIf}
    !insertmacro ReadMode UPGRADE upgrade
    !insertmacro ReadMode REPAIR repair
    !insertmacro ReadMode UNINSTALL uninstall
    Call ResolveCopy
    Call SetOptions
    ${If} ${Silent}
        Call CheckMode
    ${EndIf}
FunctionEnd

Function un.onInit
    SetShellVarContext current
    ReadRegStr $0 HKCU "${OTHERKEY}" "InstallLocation"
    ${If} $INSTDIR == $0
        StrCpy $appKey "${OTHERKEY}"
        StrCpy $displayName "${OTHER}"
    ${Else}
        StrCpy $appKey "${MAINKEY}"
        StrCpy $displayName "${GAME}"
    ${EndIf}
FunctionEnd

Function CheckMode
    ${If} $installed == ""
    ${AndIf} $mode != "install"
        !insertmacro Fail "This copy is not installed. Choose Install first."
    ${EndIf}
    ${If} $newerVersion == 1
    ${AndIf} $mode != "uninstall"
        !insertmacro Fail "A newer version is installed. Use the newer Setup to manage it."
    ${EndIf}
    ; Running a cached maintenance tool locks the file itself. Start the
    ; registered uninstaller and exit so it can remove that file as well.
    ${If} $mode == "uninstall"
    ${AndIf} $EXEPATH == "$INSTDIR\Maintenance.exe"
        ClearErrors
        ${If} ${Silent}
            Exec '"$INSTDIR\Uninstall.exe" /S'
        ${Else}
            Exec '"$INSTDIR\Uninstall.exe"'
        ${EndIf}
        ${If} ${Errors}
            !insertmacro Fail "Download Setup again to restore the missing uninstaller."
        ${EndIf}
        ; Quit from .onInit otherwise reports cancellation after a successful handoff.
        SetErrorLevel 0
        Quit
    ${EndIf}
FunctionEnd

Function CheckFolder
    ${If} $installed == ""
        ; Never adopt an existing folder full of someone else's files.
        IfFileExists "$INSTDIR\*.*" 0 targetOK
        FindFirst $0 $1 "$INSTDIR\*.*"
        loop:
            StrCmp $1 "" empty
            StrCmp $1 "." skip
            StrCmp $1 ".." skip
            FindClose $0
            Goto invalid
        skip:
            FindNext $0 $1
            Goto loop
        empty:
            FindClose $0
    ${EndIf}
    targetOK:
    ReadRegStr $0 HKCU "$otherKey" "InstallLocation"
    ${If} $INSTDIR != $0
        Return
    ${EndIf}
    invalid:
    MessageBox MB_ICONSTOP|MB_OK "Choose a new or empty folder. Each copy needs its own folder." /SD IDOK
    ${If} ${Silent}
        SetErrorLevel 2
        Quit
    ${EndIf}
    Abort
FunctionEnd

Function CheckTarget
    Call CheckFolder
    ${If} $slot == 0
    ${AndIf} ${FileExists} "$INSTDIR\second-copy.flag"
        !insertmacro Fail "This folder belongs to the second copy."
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\${EXE}"
        System::Call 'kernel32::CreateFileW(w "$INSTDIR\${EXE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p .r0'
        ${If} $0 == -1
            !insertmacro Fail "Close $displayName before changing it. The game file is in use."
        ${EndIf}
        System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
FunctionEnd

Function ChooseAction
    !insertmacro MUI_HEADER_TEXT "Manage your game" "Choose a copy and the action you want to take."
    nsDialogs::Create 1018
    Pop $0
    ${NSD_CreateDropList} 0 0 100% 70u ""
    Pop $copyList
    ${NSD_CB_AddString} $copyList "Main copy"
    ${NSD_CB_AddString} $copyList "Second copy   (separate saves and settings)"
    ${NSD_CB_SetSelectionIndex} $copyList $slot
    ${NSD_OnChange} $copyList SwitchCopy
    ${NSD_CreateLabel} 0 20u 100% 12u ""
    Pop $statusLabel
    SetCtlColors $statusLabel 0x175651 transparent
    ${NSD_CreateLabel} 0 33u 100% 21u ""
    Pop $locationLabel
    ${NSD_CreateRadioButton} 0 52u 100% 13u ""
    Pop $installBtn
    ${NSD_CreateLabel} 11u 66u 96% 12u "Choose optional source code and shortcuts."
    Pop $0
    ${NSD_CreateRadioButton} 0 81u 100% 13u "Repair game files"
    Pop $repairBtn
    ${NSD_CreateLabel} 11u 95u 96% 12u "Restore installed features using this version of Setup."
    Pop $0
    ${NSD_CreateRadioButton} 0 110u 100% 13u "Uninstall this copy"
    Pop $removeBtn
    ${NSD_CreateLabel} 11u 124u 96% 12u "Keep saved decks, cards and settings."
    Pop $0
    Call RefreshAction
    nsDialogs::Show
FunctionEnd

Function SwitchCopy
    Pop $0
    ${NSD_CB_GetSelectionIndex} $copyList $slot
    StrCpy $mode "install"
    Call RefreshAction
FunctionEnd

Function RefreshAction
    Call ResolveCopy
    ${NSD_SetText} $installBtn "$verb"
    ${NSD_SetText} $locationLabel "$INSTDIR"
    EnableWindow $installBtn 1
    EnableWindow $repairBtn 1
    EnableWindow $removeBtn 1
    ${If} $installed == ""
        ${NSD_SetText} $statusLabel "Available for installation"
        EnableWindow $repairBtn 0
        EnableWindow $removeBtn 0
        StrCpy $mode "install"
    ${Else}
        ${NSD_SetText} $statusLabel "Installed version   $version"
        ${If} $newerVersion == 1
            ${NSD_SetText} $installBtn "Use the newer Setup to change this installation"
            EnableWindow $installBtn 0
            EnableWindow $repairBtn 0
            StrCpy $mode "newer"
        ${EndIf}
    ${EndIf}
    ${NSD_Uncheck} $installBtn
    ${NSD_Uncheck} $repairBtn
    ${NSD_Uncheck} $removeBtn
    ${If} $mode == "repair"
        ${NSD_Check} $repairBtn
    ${ElseIf} $mode == "uninstall"
        ${NSD_Check} $removeBtn
    ${ElseIf} $mode != "newer"
        ${NSD_Check} $installBtn
    ${EndIf}
FunctionEnd

Function ActionLeave
    ${If} $newerVersion == 1
        ${NSD_GetState} $removeBtn $0
        ${If} $0 != ${BST_CHECKED}
            MessageBox MB_OK "A newer version is installed. Open its Maintenance.exe to make changes."
            Abort
        ${EndIf}
    ${EndIf}
    StrCpy $mode "install"
    ${NSD_GetState} $repairBtn $0
    ${If} $0 == ${BST_CHECKED}
        StrCpy $mode "repair"
    ${EndIf}
    ${NSD_GetState} $removeBtn $0
    ${If} $0 == ${BST_CHECKED}
        StrCpy $mode "uninstall"
    ${EndIf}
    Call CheckMode
    ${If} $slot != $lastSlot
    ${OrIf} $mode == "repair"
        Call SetOptions
    ${EndIf}
    StrCpy $lastSlot $slot
FunctionEnd

Function SkipOptions
    ${If} $mode == "repair"
    ${OrIf} $mode == "uninstall"
        Abort
    ${EndIf}
FunctionEnd

Function DirectoryPre
    ${If} $installed != ""
        Abort
    ${EndIf}
FunctionEnd

Function ConfirmAction
    StrCpy $0 "$verb"
    StrCpy $1 "Install"
    ${If} $installed != ""
        StrCpy $1 "Upgrade"
        ${If} $version == "${GAME_VERSION}"
            StrCpy $1 "Apply"
        ${EndIf}
    ${EndIf}
    StrCpy $2 "Includes the game and all 1,000 card faces."
    ${If} $mode == "repair"
        StrCpy $0 "Restore game files and selected components"
        StrCpy $1 "Repair"
    ${ElseIf} $mode == "uninstall"
        StrCpy $0 "Remove this copy and its installed components"
        StrCpy $1 "Uninstall"
        StrCpy $2 "The game files, shortcuts and installed source archive will be removed. Other copies will stay installed."
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "Review changes" "Check the selected copy before continuing."
    nsDialogs::Create 1018
    Pop $3
    GetDlgItem $4 $HWNDPARENT 1
    SendMessage $4 ${WM_SETTEXT} 0 "STR:$1"
    ${NSD_CreateLabel} 0 2u 100% 14u "$0"
    Pop $3
    SetCtlColors $3 0x175651 transparent
    ${NSD_CreateLabel} 0 20u 100% 12u "$displayName"
    Pop $3
    ${NSD_CreateLabel} 0 35u 100% 26u "$INSTDIR"
    Pop $3
    ${If} $mode != "uninstall"
        ${If} ${SectionIsSelected} ${Source}
            StrCpy $2 "$2$\r$\nSource code archive"
        ${EndIf}
        ${If} ${SectionIsSelected} ${Desktop}
            StrCpy $2 "$2$\r$\nDesktop shortcut"
        ${EndIf}
        ${If} ${SectionIsSelected} ${StartMenu}
            StrCpy $2 "$2$\r$\nStart menu shortcut"
        ${EndIf}
    ${EndIf}
    ${NSD_CreateLabel} 0 62u 100% 53u "$2"
    Pop $3
    ${NSD_CreateLabel} 0 120u 100% 24u "Your collection, decks and settings will stay in your profile."
    Pop $3
    nsDialogs::Show
FunctionEnd

Function FinishPre
    ${If} $mode == "uninstall"
        Abort
    ${EndIf}
    SetOutPath "$INSTDIR"
FunctionEnd
