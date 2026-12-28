; La app exige administrador. La función de fábrica la abre sin él y Windows lo rechaza; el instalador ya tiene permiso.
!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_RUN
  !undef MUI_FINISHPAGE_RUN_FUNCTION
  !define MUI_FINISHPAGE_RUN "$INSTDIR\${MAINBINARYNAME}.exe"
!macroend

; Antes de cambiar o quitar el programa: apaga el hotspot, deshace los cambios de red y cierra la app.
!macro CLOSE_APP
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    DetailPrint "Deteniendo el hotspot…"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    StrCpy $R8 0
    ${Do}
      nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
      Pop $R9
      ${If} $R9 <> 0
        ${ExitDo}
      ${EndIf}
      Sleep 500
      IntOp $R8 $R8 + 1
    ${LoopUntil} $R8 > 60
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro CLOSE_APP
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CLOSE_APP
  ${If} $UpdateMode <> 1
    nsExec::Exec 'schtasks /delete /f /tn DaleWifi'
    Pop $R9
    SetShellVarContext current
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\DaleWifi.Hotspot"
    ${If} $DeleteAppDataCheckboxState = 1
      RMDir /r "$LOCALAPPDATA\DaleWifi"
    ${EndIf}
    SetShellVarContext all
  ${EndIf}
!macroend
