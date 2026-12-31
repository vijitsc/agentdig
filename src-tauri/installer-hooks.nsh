; Removes the daily archive task and the entry in Explorer's right-click menu.
; The archive itself is kept. After an update, the app sets them up again when
; it starts.
!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "AgentDig archive" /F'
  Pop $0
  DeleteRegKey HKCU "Software\Classes\*\shell\AgentDig"
!macroend
