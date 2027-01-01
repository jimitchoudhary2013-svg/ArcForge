; Radium used to be called Galideck, ARCFORGE and GameDeck. The library lives
;  in a folder of its own that all of them share, so moving over means:
; close the old one, remove its program files, and keep "start with Windows" if
; it was on.

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"

Var OldFolder
Var OldStart
Var OldStartForAll

!macro REMOVE_OLD OLD_NAME OLD_EXE
  ReadRegStr $OldFolder HKCU "${UNINSTALL_KEY}\${OLD_NAME}" "InstallLocation"
  ; Written with quotes around it.
  StrCpy $R1 $OldFolder 1
  StrCmp $R1 '"' 0 +2
    StrCpy $OldFolder $OldFolder -1 1
  ReadRegStr $R1 HKCU "${RUN_KEY}" "${OLD_NAME}"
  ${If} $R1 != ""
    StrCpy $OldStart $R1
  ${EndIf}
  ; Written there when the app ran as administrator.
  ReadRegStr $R1 HKLM "${RUN_KEY}" "${OLD_NAME}"
  ${If} $R1 != ""
    StrCpy $OldStartForAll $R1
  ${EndIf}

  ${If} $OldFolder != ""
  ${AndIf} ${FileExists} "$OldFolder\uninstall.exe"
    ; Windows cannot replace a program that is running. The old one saves
    ; playtime every half minute.
    nsExec::Exec 'taskkill /IM ${OLD_EXE}'
    Pop $R1
    Sleep 1500
    nsExec::Exec 'taskkill /F /IM ${OLD_EXE}'
    Pop $R1
    ; "_?=" makes it wait until it is done. Silent, it leaves the library alone.
    ExecWait '"$OldFolder\uninstall.exe" /S _?=$OldFolder' $R1
    Delete "$OldFolder\uninstall.exe"
    RMDir "$OldFolder"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  StrCpy $OldStart ""
  StrCpy $OldStartForAll ""
  !insertmacro REMOVE_OLD "GameDeck" "gamedeck.exe"
  !insertmacro REMOVE_OLD "ARCFORGE" "ARCFORGE.exe"
  !insertmacro REMOVE_OLD "Galideck" "Galideck.exe"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $OldStart != ""
    WriteRegStr HKCU "${RUN_KEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --hidden'
    DeleteRegValue HKCU "${RUN_KEY}" "GameDeck"
    DeleteRegValue HKCU "${RUN_KEY}" "ARCFORGE"
    DeleteRegValue HKCU "${RUN_KEY}" "Galideck"
  ${EndIf}
  ${If} $OldStartForAll != ""
    ; Does nothing without the rights for it.
    WriteRegStr HKLM "${RUN_KEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe" --hidden'
    DeleteRegValue HKLM "${RUN_KEY}" "GameDeck"
    DeleteRegValue HKLM "${RUN_KEY}" "ARCFORGE"
    DeleteRegValue HKLM "${RUN_KEY}" "Galideck"
  ${EndIf}
  ; Windows' list of apps shows all four numbers, without the plus sign.
  WriteRegStr HKCU "${UNINSTALL_KEY}\${PRODUCTNAME}" "DisplayVersion" "${VERSIONWITHBUILD}"
!macroend
