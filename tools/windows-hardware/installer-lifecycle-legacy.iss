; CI fixture only. Original installer.iss from 88fcefc26fd6d38c1f9744673643d5f107d71883.
; Compiled separately in each role's clean staging directory by build.py.
#pragma message "Inno Setup compiler " + DecodeVer(VER)
#if (VER < EncodeVer(6, 3, 0)) || (VER >= EncodeVer(7, 0, 0))
  #error Expected Inno Setup 6.3 or later in the 6.x series
#endif

[Setup]
AppId=StreamIOHardware{#KitRole}
AppName=Stream IO {#KitRole}
AppVersion={#KitTag}
AppVerName=Stream IO {#KitRole} {#KitTag} (unsigned hardware preview)
OutputBaseFilename=Stream-IO-{#KitRole}-{#KitTag}-windows-x64
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.17134
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Stream IO {#KitRole}
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
AlwaysShowDirOnReadyPage=yes
CloseApplications=no
RestartApplications=no
WizardStyle=modern
InfoBeforeFile=Start-Here.txt

[Files]
; Only literal Source entries generated from the validated role inventory.
#include "payload.iss"

[Icons]
Name: "{userprograms}\Stream IO {#KitRole}\First Run"; Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"
Name: "{userprograms}\Stream IO {#KitRole}\Start Here"; Filename: "{app}\Start-Here.txt"; WorkingDir: "{app}"
Name: "{userprograms}\Stream IO {#KitRole}\Uninstall Stream IO {#KitRole}"; Filename: "{uninstallexe}"
