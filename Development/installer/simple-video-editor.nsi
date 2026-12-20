; Simple Video Editor installer and uninstaller.
;
; Build with Development/scripts/build-installer.ps1. It passes VERSION, ICON, OUT_FILE and two
; generated lists: FILES_NSH installs every file of the verified portable bundle, and
; UNFILES_NSH removes exactly those files, so the uninstaller never deletes anything else.
;
; Scope: setup runs without administrator rights. "Just me" installs to
; %LOCALAPPDATA%\Programs and registers under HKCU. "Everyone on this PC" relaunches setup
; elevated with /ALLUSERS and uses Program Files and HKLM.
;
; Silent use: setup.exe /S [/CURRENTUSER | /ALLUSERS] [/D=folder]. /ALLUSERS must already be
; elevated; otherwise setup exits with 740 (elevation required). uninstall.exe /S keeps
; settings, recovery data and generated previews.
;
; A running editor is never closed: setup asks the user to close it, and silent setup fails.

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!ifndef VERSION
  !error "pass /DVERSION=x.y.z"
!endif
!ifndef FILES_NSH
  !error "pass /DFILES_NSH=<generated install list>"
!endif
!ifndef UNFILES_NSH
  !error "pass /DUNFILES_NSH=<generated uninstall list>"
!endif
!ifndef ICON
  !error "pass /DICON=<app.ico>"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "SimpleVideoEditor-${VERSION}-win-x64-setup.exe"
!endif

!define APP_NAME "Simple Video Editor"
!define APP_EXE "Simple Video Editor.exe"
!define PUBLISHER "Simple Video Editor contributors"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SimpleVideoEditor"
!define APP_PATHS_KEY "Software\Microsoft\Windows\CurrentVersion\App Paths\${APP_EXE}"
!define CLASSES "Software\Classes"
!define APPLICATION_KEY "${CLASSES}\Applications\${APP_EXE}"
!define VIDEO_PROGID "SimpleVideoEditor.Video"
!define PROJECT_PROGID "SimpleVideoEditor.Project"
!define APP_KEY "Software\SimpleVideoEditor"
!define CAPABILITIES_KEY "${APP_KEY}\Capabilities"
!define REGISTERED_APPS_KEY "Software\RegisteredApplications"
; Shared with portable copies of the editor (see startup.rs and ui.rs).
!define DATA_FOLDER "SimpleVideoEditor"
!define SHCNE_ASSOCCHANGED 0x08000000

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"
!include "Sections.nsh"
!include "x64.nsh"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
; Empty so that .onInit can tell whether /D= chose a folder; ApplyScope fills it otherwise.
InstallDir ""
BrandingText "${APP_NAME} v${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "FileDescription" "${APP_NAME} setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 ${PUBLISHER} (MIT)"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP_NAME}"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp

Page custom ScopeShow ScopeLeave
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Every uninstall question is asked on this page, before anything is removed.
UninstPage custom un.OptionsShow un.OptionsLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Var AllUsers        ; "1" installs for everyone
Var ScopeFixed      ; "1" when /ALLUSERS or /CURRENTUSER chose the scope
Var CustomDir       ; "1" when /D= chose the folder
Var ScopeFlag       ; passed to the uninstaller
Var RadioMe
Var RadioAll
Var UnHasData
Var UnHasCache
Var UnDeleteCache
Var UnDeleteSettings
Var UnChkCache
Var UnChkSettings

; ---------------------------------------------------------------------------
; Shared helpers
; ---------------------------------------------------------------------------

; Files a running editor holds cannot be replaced or removed. Never close it: ask the user,
; and fail silent runs so a script can retry later.
!macro EnsureAppClosed PREFIX
Function ${PREFIX}EnsureAppClosed
  ${DoWhile} ${FileExists} "$INSTDIR\${APP_EXE}"
    ClearErrors
    FileOpen $R0 "$INSTDIR\${APP_EXE}" a
    ${IfNot} ${Errors}
      FileClose $R0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP_NAME} is running from $INSTDIR.$\r$\n$\r$\nSave your work and close it, then choose Retry." /SD IDCANCEL IDRETRY retry
    SetErrorLevel 5
    Abort "${APP_NAME} is still running. Nothing was changed."
    retry:
  ${Loop}
FunctionEnd
!macroend
!insertmacro EnsureAppClosed ""
!insertmacro EnsureAppClosed "un."

!macro IsAdmin RESULT
  UserInfo::GetAccountType
  Pop ${RESULT}
!macroend

!macro NotifyAssociations
  System::Call 'shell32::SHChangeNotify(i ${SHCNE_ASSOCCHANGED}, i 0, p 0, p 0)'
!macroend

; Video types offered in "Open with". They match the editor's import filter, except .ts,
; which is also the TypeScript extension.
!macro ForEachVideoType MACRO
  !insertmacro ${MACRO} ".mp4"
  !insertmacro ${MACRO} ".mkv"
  !insertmacro ${MACRO} ".mov"
  !insertmacro ${MACRO} ".webm"
  !insertmacro ${MACRO} ".avi"
  !insertmacro ${MACRO} ".m4v"
!macroend

; ---------------------------------------------------------------------------
; Install scope
; ---------------------------------------------------------------------------

Function ApplyScope
  ${If} $AllUsers == "1"
    SetShellVarContext all
    StrCpy $ScopeFlag "/ALLUSERS"
    ${If} $CustomDir != "1"
      ReadRegStr $R1 HKLM "${UNINSTALL_KEY}" "InstallLocation"
      ${If} $R1 != ""
        StrCpy $INSTDIR $R1
      ${Else}
        StrCpy $INSTDIR "$PROGRAMFILES64\${APP_NAME}"
      ${EndIf}
    ${EndIf}
  ${Else}
    SetShellVarContext current
    StrCpy $ScopeFlag "/CURRENTUSER"
    ${If} $CustomDir != "1"
      ReadRegStr $R1 HKCU "${UNINSTALL_KEY}" "InstallLocation"
      ${If} $R1 != ""
        StrCpy $INSTDIR $R1
      ${Else}
        StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${APP_NAME}"
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

; Elevated relaunch for an all-users install. Returns "1" when the elevated setup started.
Function RelaunchElevated
  ClearErrors
  ${If} $CustomDir == "1"
    ExecShell "runas" "$EXEPATH" "/ALLUSERS /D=$INSTDIR"
  ${Else}
    ExecShell "runas" "$EXEPATH" "/ALLUSERS"
  ${EndIf}
  ${If} ${Errors}
    Push "0"
  ${Else}
    Push "1"
  ${EndIf}
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "${APP_NAME} needs 64-bit Windows 10 or Windows 11." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  SetRegView 64
  StrCpy $CustomDir "0"
  ${If} $INSTDIR != ""
    StrCpy $CustomDir "1"
  ${EndIf}
  StrCpy $AllUsers "0"
  StrCpy $ScopeFixed "0"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ALLUSERS" $R1
  ${IfNot} ${Errors}
    StrCpy $AllUsers "1"
    StrCpy $ScopeFixed "1"
  ${Else}
    ClearErrors
    ${GetOptions} $R0 "/CURRENTUSER" $R1
    ${IfNot} ${Errors}
      StrCpy $ScopeFixed "1"
    ${Else}
      ; Offer the scope of an existing installation first.
      ReadRegStr $R1 HKLM "${UNINSTALL_KEY}" "InstallLocation"
      ReadRegStr $R2 HKCU "${UNINSTALL_KEY}" "InstallLocation"
      ${If} $R1 != ""
      ${AndIf} $R2 == ""
        StrCpy $AllUsers "1"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ${If} $AllUsers == "1"
  ${AndIf} $ScopeFixed == "1"
    !insertmacro IsAdmin $R1
    ${If} $R1 != "Admin"
      ${If} ${Silent}
        SetErrorLevel 740
        Quit
      ${EndIf}
      Call RelaunchElevated
      Pop $R1
      ${If} $R1 != "1"
        SetErrorLevel 1223
      ${EndIf}
      Quit
    ${EndIf}
  ${EndIf}
  Call ApplyScope
  Call ApplyPreviousChoices
FunctionEnd

Function ScopeShow
  ${If} $ScopeFixed == "1"
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Choose who can use ${APP_NAME}" "Install it for your account only, or for every account on this PC."
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  ${NSD_CreateRadioButton} 0 0 100% 12u "Just &me (recommended, no administrator rights needed)"
  Pop $RadioMe
  ${NSD_CreateLabel} 12u 14u 95% 20u "Installs to your user folder. Shortcuts and the $\"Open with$\" entries appear for you only."
  Pop $R0
  ${NSD_CreateRadioButton} 0 40u 100% 12u "&Everyone on this PC (requires administrator rights)"
  Pop $RadioAll
  ${NSD_CreateLabel} 12u 54u 95% 20u "Installs to Program Files. Windows asks for permission, and setup continues as administrator."
  Pop $R0
  ReadRegStr $R1 HKLM "${UNINSTALL_KEY}" "DisplayVersion"
  ReadRegStr $R2 HKCU "${UNINSTALL_KEY}" "DisplayVersion"
  ${If} $R1 != ""
  ${OrIf} $R2 != ""
    ${If} $R1 != ""
    ${AndIf} $R2 != ""
      StrCpy $R3 "v$R2 is installed for you and v$R1 for everyone on this PC."
    ${ElseIf} $R1 != ""
      StrCpy $R3 "v$R1 is already installed for everyone on this PC."
    ${Else}
      StrCpy $R3 "v$R2 is already installed for you."
    ${EndIf}
    ${NSD_CreateLabel} 0 84u 100% 24u "$R3 Choose the same option to update it. Your settings, projects and recordings are kept."
    Pop $R0
  ${EndIf}
  ${If} $AllUsers == "1"
    ${NSD_Check} $RadioAll
  ${Else}
    ${NSD_Check} $RadioMe
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function ScopeLeave
  ${NSD_GetState} $RadioAll $R0
  ${If} $R0 == ${BST_CHECKED}
    !insertmacro IsAdmin $R1
    ${If} $R1 != "Admin"
      Call RelaunchElevated
      Pop $R1
      ${If} $R1 == "1"
        Quit
      ${EndIf}
      MessageBox MB_ICONINFORMATION "Installing for everyone needs administrator rights. Choose Just me to install without them."
      Abort
    ${EndIf}
    StrCpy $R2 "1"
  ${Else}
    StrCpy $R2 "0"
  ${EndIf}
  ${If} $R2 != $AllUsers
    StrCpy $AllUsers $R2
    Call ApplyScope
    Call ApplyPreviousChoices
  ${EndIf}
FunctionEnd

; Start the editor as the signed-in user, never elevated: Explorer launches it.
Function LaunchApp
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${APP_EXE}"'
FunctionEnd

; ---------------------------------------------------------------------------
; Registration
; ---------------------------------------------------------------------------

!macro WriteOpenCommand KEY
  WriteRegStr SHCTX "${KEY}\DefaultIcon" "" '"$INSTDIR\${APP_EXE}",0'
  WriteRegStr SHCTX "${KEY}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
!macroend

!macro RegisterVideoType EXT
  WriteRegStr SHCTX "${CLASSES}\${EXT}\OpenWithProgids" "${VIDEO_PROGID}" ""
  WriteRegStr SHCTX "${APPLICATION_KEY}\SupportedTypes" "${EXT}" ""
  WriteRegStr SHCTX "${CAPABILITIES_KEY}\FileAssociations" "${EXT}" "${VIDEO_PROGID}"
!macroend

!macro UnregisterVideoType EXT
  DeleteRegValue SHCTX "${CLASSES}\${EXT}\OpenWithProgids" "${VIDEO_PROGID}"
  DeleteRegKey /ifempty SHCTX "${CLASSES}\${EXT}\OpenWithProgids"
  DeleteRegKey /ifempty SHCTX "${CLASSES}\${EXT}"
!macroend

Function RegisterApplication
  ; Setup takes over from a portable copy registered in the editor (open_with.rs).
  DeleteRegValue HKCU "${APP_KEY}" "PortableOpenWith"
  WriteRegStr SHCTX "${APPLICATION_KEY}" "FriendlyAppName" "${APP_NAME}"
  !insertmacro WriteOpenCommand "${APPLICATION_KEY}"
  WriteRegStr SHCTX "${CAPABILITIES_KEY}" "ApplicationName" "${APP_NAME}"
  WriteRegStr SHCTX "${CAPABILITIES_KEY}" "ApplicationDescription" "Trim, arrange and export game recordings."
  WriteRegStr SHCTX "${REGISTERED_APPS_KEY}" "${APP_NAME}" "${CAPABILITIES_KEY}"
FunctionEnd

; Adds the editor to "Open with" for videos without taking over their default app.
Function RegisterVideos
  Call RegisterApplication
  WriteRegStr SHCTX "${CLASSES}\${VIDEO_PROGID}" "" "Video recording"
  WriteRegStr SHCTX "${CLASSES}\${VIDEO_PROGID}" "FriendlyTypeName" "Video recording"
  !insertmacro WriteOpenCommand "${CLASSES}\${VIDEO_PROGID}"
  !insertmacro ForEachVideoType RegisterVideoType
FunctionEnd

; Opens .sveproject files with the editor. The extension is claimed only when no other
; app owns it.
Function RegisterProjects
  Call RegisterApplication
  WriteRegStr SHCTX "${CLASSES}\${PROJECT_PROGID}" "" "${APP_NAME} project"
  WriteRegStr SHCTX "${CLASSES}\${PROJECT_PROGID}" "FriendlyTypeName" "${APP_NAME} project"
  !insertmacro WriteOpenCommand "${CLASSES}\${PROJECT_PROGID}"
  ReadRegStr $R0 SHCTX "${CLASSES}\.sveproject" ""
  ${If} $R0 == ""
  ${OrIf} $R0 == "${PROJECT_PROGID}"
    WriteRegStr SHCTX "${CLASSES}\.sveproject" "" "${PROJECT_PROGID}"
  ${EndIf}
  WriteRegStr SHCTX "${CLASSES}\.sveproject\OpenWithProgids" "${PROJECT_PROGID}" ""
  WriteRegStr SHCTX "${APPLICATION_KEY}\SupportedTypes" ".sveproject" ""
  WriteRegStr SHCTX "${CAPABILITIES_KEY}\FileAssociations" ".sveproject" "${PROJECT_PROGID}"
FunctionEnd

; Removes only the keys and values setup created.
Function un.Unregister
  !insertmacro ForEachVideoType UnregisterVideoType
  ReadRegStr $R0 SHCTX "${CLASSES}\.sveproject" ""
  ${If} $R0 == "${PROJECT_PROGID}"
    DeleteRegValue SHCTX "${CLASSES}\.sveproject" ""
  ${EndIf}
  !insertmacro UnregisterVideoType ".sveproject"
  DeleteRegValue SHCTX "${CLASSES}\.sveproject\OpenWithProgids" "${PROJECT_PROGID}"
  DeleteRegKey /ifempty SHCTX "${CLASSES}\.sveproject\OpenWithProgids"
  DeleteRegKey /ifempty SHCTX "${CLASSES}\.sveproject"
  DeleteRegKey SHCTX "${CLASSES}\${VIDEO_PROGID}"
  DeleteRegKey SHCTX "${CLASSES}\${PROJECT_PROGID}"
  DeleteRegKey SHCTX "${APPLICATION_KEY}"
  DeleteRegValue SHCTX "${REGISTERED_APPS_KEY}" "${APP_NAME}"
  DeleteRegKey SHCTX "${CAPABILITIES_KEY}"
  DeleteRegKey /ifempty SHCTX "${APP_KEY}"
  DeleteRegKey SHCTX "${APP_PATHS_KEY}"
FunctionEnd

; ---------------------------------------------------------------------------
; Sections
; ---------------------------------------------------------------------------

Section "${APP_NAME} (required)" SecCore
  SectionIn RO
  Call EnsureAppClosed

  ; Remove the previous version's files first so none are left behind.
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    DetailPrint "Removing the previous version..."
    ExecWait '"$INSTDIR\uninstall.exe" /S $ScopeFlag _?=$INSTDIR' $R0
    ${If} $R0 != 0
      SetErrorLevel 5
      Abort "The previous version could not be removed (code $R0). Nothing else was changed."
    ${EndIf}
    Delete "$INSTDIR\uninstall.exe"
  ${EndIf}

  !include "${FILES_NSH}"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\${APP_EXE}",0'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe" $ScopeFlag'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S $ScopeFlag'
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $R0 $R1 $R2
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "EstimatedSize" $R0
  WriteRegStr SHCTX "${APP_PATHS_KEY}" "" "$INSTDIR\${APP_EXE}"
  WriteRegStr SHCTX "${APP_PATHS_KEY}" "Path" "$INSTDIR"
SectionEnd

Section "Start menu shortcut" SecStartMenu
  CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
SectionEnd

Section "$\"Open with$\" menu for videos" SecOpenWith
  Call RegisterVideos
SectionEnd

Section "Open project files" SecProjects
  Call RegisterProjects
SectionEnd

Section "-Notify"
  !insertmacro NotifyAssociations
SectionEnd

; Updates keep the previous choices; new installs use the section defaults.
; (Defined after the sections so their IDs exist.)
Function ApplyPreviousChoices
  ReadRegStr $R0 SHCTX "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $R0 == ""
    Return
  ${EndIf}
  !insertmacro UnselectSection ${SecStartMenu}
  ${If} ${FileExists} "$SMPROGRAMS\${APP_NAME}.lnk"
    !insertmacro SelectSection ${SecStartMenu}
  ${EndIf}
  !insertmacro UnselectSection ${SecDesktop}
  ${If} ${FileExists} "$DESKTOP\${APP_NAME}.lnk"
    !insertmacro SelectSection ${SecDesktop}
  ${EndIf}
  !insertmacro UnselectSection ${SecOpenWith}
  ReadRegStr $R1 SHCTX "${CAPABILITIES_KEY}\FileAssociations" ".mp4"
  ${If} $R1 != ""
    !insertmacro SelectSection ${SecOpenWith}
  ${EndIf}
  !insertmacro UnselectSection ${SecProjects}
  ReadRegStr $R1 SHCTX "${CAPABILITIES_KEY}\FileAssociations" ".sveproject"
  ${If} $R1 != ""
    !insertmacro SelectSection ${SecProjects}
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecCore} "The editor with its media tools and documentation."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "Adds ${APP_NAME} to the Start menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Adds a ${APP_NAME} shortcut to the desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecOpenWith} "Lists the editor under $\"Open with$\" for MP4, MKV, MOV, WebM, AVI and M4V. Default apps stay unchanged."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecProjects} "Opens .sveproject files in the editor when you double-click them."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ---------------------------------------------------------------------------
; Uninstaller
; ---------------------------------------------------------------------------

Function un.onInit
  SetRegView 64
  StrCpy $AllUsers "0"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/ALLUSERS" $R1
  ${IfNot} ${Errors}
    StrCpy $AllUsers "1"
  ${Else}
    ClearErrors
    ${GetOptions} $R0 "/CURRENTUSER" $R1
    ${If} ${Errors}
      ; Without a flag, recognize an all-users installation by its location.
      ReadRegStr $R1 HKLM "${UNINSTALL_KEY}" "InstallLocation"
      ${If} $R1 == $INSTDIR
        StrCpy $AllUsers "1"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $AllUsers == "1"
    !insertmacro IsAdmin $R1
    ${If} $R1 != "Admin"
      ${If} ${Silent}
        SetErrorLevel 740
        Quit
      ${EndIf}
      ExecShell "runas" "$EXEPATH" "/ALLUSERS _?=$INSTDIR"
      Quit
    ${EndIf}
    SetShellVarContext all
  ${Else}
    SetShellVarContext current
  ${EndIf}

  ; Data lives in the profile of the account running the uninstaller.
  SetShellVarContext current
  StrCpy $UnHasData "0"
  StrCpy $UnHasCache "0"
  ${If} ${FileExists} "$LOCALAPPDATA\${DATA_FOLDER}\*.*"
    StrCpy $UnHasData "1"
  ${EndIf}
  ${If} ${FileExists} "$LOCALAPPDATA\${DATA_FOLDER}\cache\*.*"
    StrCpy $UnHasCache "1"
  ${EndIf}
  StrCpy $UnDeleteCache "0"
  StrCpy $UnDeleteSettings "0"
  ${If} $AllUsers == "1"
    SetShellVarContext all
  ${EndIf}
FunctionEnd

Function un.OptionsShow
  ${If} $UnHasData != "1"
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Uninstall options" "Choose what else to remove. Unchecked items stay on this PC."
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 30u "Your projects and recordings are never removed. ${APP_NAME} also keeps data in your user folder, which portable copies of the editor share."
  Pop $R0
  ${NSD_CreateCheckbox} 0 36u 100% 12u "Delete generated previews and thumbnails"
  Pop $UnChkCache
  ${If} $UnHasCache != "1"
    EnableWindow $UnChkCache 0
  ${EndIf}
  ${NSD_CreateCheckbox} 0 52u 100% 12u "Delete settings, window layout and unsaved project recovery"
  Pop $UnChkSettings
  ${NSD_SetState} $UnChkCache $UnDeleteCache
  ${NSD_SetState} $UnChkSettings $UnDeleteSettings
  nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
  ${NSD_GetState} $UnChkCache $R0
  ${If} $R0 == ${BST_CHECKED}
    StrCpy $UnDeleteCache "1"
  ${Else}
    StrCpy $UnDeleteCache "0"
  ${EndIf}
  ${NSD_GetState} $UnChkSettings $R0
  ${If} $R0 == ${BST_CHECKED}
    StrCpy $UnDeleteSettings "1"
  ${Else}
    StrCpy $UnDeleteSettings "0"
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.EnsureAppClosed

  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  !include "${UNFILES_NSH}"
  Delete "$INSTDIR\uninstall.exe"
  ; Removed only when nothing else is left in it.
  RMDir "$INSTDIR"

  Call un.Unregister
  DeleteRegKey SHCTX "${UNINSTALL_KEY}"
  !insertmacro NotifyAssociations

  SetShellVarContext current
  ${If} $UnDeleteCache == "1"
    DetailPrint "Deleting generated previews..."
    RMDir /r "$LOCALAPPDATA\${DATA_FOLDER}\cache"
  ${EndIf}
  ${If} $UnDeleteSettings == "1"
    DetailPrint "Deleting settings and recovery data..."
    FindFirst $R0 $R1 "$LOCALAPPDATA\${DATA_FOLDER}\*.*"
    ${DoWhile} $R1 != ""
      ${If} $R1 != "."
      ${AndIf} $R1 != ".."
      ${AndIf} $R1 != "cache"
        ${If} ${FileExists} "$LOCALAPPDATA\${DATA_FOLDER}\$R1\*.*"
          RMDir /r "$LOCALAPPDATA\${DATA_FOLDER}\$R1"
        ${Else}
          Delete "$LOCALAPPDATA\${DATA_FOLDER}\$R1"
        ${EndIf}
      ${EndIf}
      FindNext $R0 $R1
    ${Loop}
    FindClose $R0
  ${EndIf}
  RMDir "$LOCALAPPDATA\${DATA_FOLDER}"
SectionEnd
