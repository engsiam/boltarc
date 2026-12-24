; BoltArc Explorer context menu — per-user (HKCU), no admin needed.
; Keep in sync with src/context_menu.rs and wix/context-menu.wxs.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\*\shell\BoltArcCompress" "" "⚡ Compress with BoltArc"
  WriteRegStr HKCU "Software\Classes\*\shell\BoltArcCompress" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\*\shell\BoltArcCompress\command" "" '"$INSTDIR\BoltArc.exe" --compress "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\shell\BoltArcCompress" "" "⚡ Compress with BoltArc"
  WriteRegStr HKCU "Software\Classes\Directory\shell\BoltArcCompress" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\Directory\shell\BoltArcCompress\command" "" '"$INSTDIR\BoltArc.exe" --compress "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\BoltArcCompress" "" "⚡ Compress this folder with BoltArc"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\BoltArcCompress" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\BoltArcCompress\command" "" '"$INSTDIR\BoltArc.exe" --compress "%V"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zip\shell\BoltArcExtract" "" "⚡ Extract with BoltArc"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zip\shell\BoltArcExtract" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zip\shell\BoltArcExtract\command" "" '"$INSTDIR\BoltArc.exe" --extract "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tar\shell\BoltArcExtract" "" "⚡ Extract with BoltArc"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tar\shell\BoltArcExtract" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tar\shell\BoltArcExtract\command" "" '"$INSTDIR\BoltArc.exe" --extract "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tgz\shell\BoltArcExtract" "" "⚡ Extract with BoltArc"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tgz\shell\BoltArcExtract" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.tgz\shell\BoltArcExtract\command" "" '"$INSTDIR\BoltArc.exe" --extract "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.gz\shell\BoltArcExtract" "" "⚡ Extract with BoltArc"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.gz\shell\BoltArcExtract" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.gz\shell\BoltArcExtract\command" "" '"$INSTDIR\BoltArc.exe" --extract "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zst\shell\BoltArcExtract" "" "⚡ Extract with BoltArc"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zst\shell\BoltArcExtract" "Icon" '"$INSTDIR\BoltArc.exe",0'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.zst\shell\BoltArcExtract\command" "" '"$INSTDIR\BoltArc.exe" --extract "%1"'
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\*\shell\BoltArcCompress"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\BoltArcCompress"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\BoltArcCompress"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.zip\shell\BoltArcExtract"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.tar\shell\BoltArcExtract"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.tgz\shell\BoltArcExtract"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.gz\shell\BoltArcExtract"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.zst\shell\BoltArcExtract"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
