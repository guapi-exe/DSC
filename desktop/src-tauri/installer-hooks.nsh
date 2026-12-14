; Register the installed per-user app once. Don't override an existing Run entry,
; a recorded user decision, or a disable in Windows Startup Apps.
!macro NSIS_HOOK_POSTINSTALL
  Push $0
  ClearErrors
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DSC"
  ${If} ${Errors}
    ClearErrors
    ReadRegStr $0 HKCU "Software\DSC\Desktop" "StartupInitialized"
    ${If} ${Errors}
      ${IfNot} ${FileExists} "$APPDATA\io.t113.desk\application.json"
        WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DSC" '"$INSTDIR\${MAINBINARYNAME}.exe" --background'
      ${EndIf}
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "Software\DSC\Desktop" "StartupInitialized" "1"
  ClearErrors
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    Push $0
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DSC"
    ${If} $0 == '"$INSTDIR\${MAINBINARYNAME}.exe" --background'
      DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "DSC"
      DeleteRegValue HKCU "Software\DSC\Desktop" "StartupInitialized"
    ${EndIf}
    ClearErrors
    Pop $0
  ${EndIf}
!macroend
