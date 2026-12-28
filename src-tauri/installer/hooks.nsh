; Added to the installer that Tauri makes.

; The full path: a program with the same name elsewhere would otherwise get the rights of the installer.
!define NETSH "$SYSDIR\netsh.exe"

; Casting: the speaker fetches the sound from the app, which the Windows firewall only allows with permission.
; This also removes "Block" entries, as those win from "Allow". Windows makes them when its question is closed.
!macro FORGET_FIREWALL
  nsExec::Exec '"${NETSH}" advfirewall firewall delete rule name=all dir=in program="$INSTDIR\${MAINBINARYNAME}.exe"'
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro FORGET_FIREWALL
  nsExec::Exec '"${NETSH}" advfirewall firewall add rule name="${PRODUCTNAME}" description="Lets speakers fetch the sound when you cast" dir=in action=allow protocol=TCP profile=private,public program="$INSTDIR\${MAINBINARYNAME}.exe" enable=yes'
  Pop $0
  ${If} $0 <> 0
    DetailPrint "The firewall permission for casting couldn't be added. Windows will ask when you cast."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro FORGET_FIREWALL
  ${EndIf}
!macroend

; With "Delete the application data" ticked. Recordings and downloads are in the Videos folder, and stay.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$APPDATA\MangoIPTV"
    RMDir /r "$LOCALAPPDATA\MangoIPTV"
  ${EndIf}
!macroend
