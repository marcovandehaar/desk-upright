; Desk Upright's additions to Tauri's NSIS installer.

; Uninstalling removes the "Start with Windows" entry (written by `login_entry` in src/shell.rs),
; so no dead entry is left behind. An upgrade runs the old uninstaller with /UPDATE first; then
; the entry stays, because the new version is about to start from the same path.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Desk Upright"
  ${EndIf}
!macroend
