; A client such as Claude Code may be running the companion program during an update. Windows does
; not let a running program be overwritten, but it can be renamed, so the update never has to wait.
!macro NSIS_HOOK_PREINSTALL
  Delete "$INSTDIR\vodcrafter-cli.old-*.exe"
  ${If} ${FileExists} "$INSTDIR\vodcrafter-cli.exe"
    ClearErrors
    Delete "$INSTDIR\vodcrafter-cli.exe"
    ${If} ${FileExists} "$INSTDIR\vodcrafter-cli.exe"
      System::Call 'kernel32::GetTickCount() i .r0'
      Rename "$INSTDIR\vodcrafter-cli.exe" "$INSTDIR\vodcrafter-cli.old-$0.exe"
    ${EndIf}
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\vodcrafter-cli.old-*.exe"
!macroend
