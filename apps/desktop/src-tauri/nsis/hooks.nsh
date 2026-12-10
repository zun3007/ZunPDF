!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document" "" "ZunPDF Document"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document" "FriendlyTypeName" "ZunPDF Document"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\Application" "ApplicationName" "ZunPDF"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\Application" "ApplicationDescription" "ZunPDF - Fast, private PDF viewer, editor & signer"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\Application" "ApplicationIcon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\shell\open" "FriendlyAppName" "ZunPDF"
  WriteRegStr HKCU "Software\Classes\ZunPDF.Document\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.pdf\OpenWithProgids" "ZunPDF.Document" ""
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe" "FriendlyAppName" "ZunPDF"
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" ".pdf" ""
  WriteRegStr HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  WriteRegStr HKCU "Software\ZunPDF\Capabilities" "ApplicationName" "ZunPDF"
  WriteRegStr HKCU "Software\ZunPDF\Capabilities" "ApplicationDescription" "ZunPDF - Fast, private PDF viewer, editor & signer"
  WriteRegStr HKCU "Software\ZunPDF\Capabilities" "ApplicationIcon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
  WriteRegStr HKCU "Software\ZunPDF\Capabilities\FileAssociations" ".pdf" "ZunPDF.Document"
  WriteRegStr HKCU "Software\RegisteredApplications" "ZunPDF" "Software\ZunPDF\Capabilities"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\RegisteredApplications" "ZunPDF"
  DeleteRegValue HKCU "Software\Classes\.pdf\OpenWithProgids" "ZunPDF.Document"
  DeleteRegKey HKCU "Software\ZunPDF\Capabilities"
  DeleteRegKey /ifempty HKCU "Software\ZunPDF"
  DeleteRegKey HKCU "Software\Classes\ZunPDF.Document"
  DeleteRegKey HKCU "Software\Classes\Applications\${MAINBINARYNAME}.exe"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
!macroend
