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
#if KitRole == "Host"
OutputBaseFilename=Stream-IO-Desktop
#elif KitRole == "Laptop"
OutputBaseFilename=Stream-IO-Laptop
#else
  #error Unknown hardware kit role
#endif
VersionInfoDescription=Stream-IO Installer ({#KitRole})
SetupIconFile=icon.ico
UninstallDisplayName=Stream-IO {#KitRole} {#KitTag} (unsigned hardware preview)
UninstallDisplayIcon={app}\Stream-IO Uninstaller.exe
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
DisableWelcomePage=no
; 6.6 added PNG support and system light/dark mode. Inno disables
; custom styles in high contrast. Keep all instructions in native controls.
#if VER >= EncodeVer(6, 6, 0)
WizardStyle=modern dynamic polar excludelightbuttons
WizardImageFile=wizard.png
WizardImageFileDynamicDark=wizard.png
WizardSmallImageFile=mark.png
WizardSmallImageFileDynamicDark=mark.png
#else
WizardStyle=modern
#endif
InfoBeforeFile=Start-Here.txt

[LangOptions]
DialogFontName=Segoe UI
DialogFontSize=9
WelcomeFontName=Segoe UI
WelcomeFontSize=14

[Messages]
SetupAppTitle=Stream-IO Installer
SetupWindowTitle=Stream-IO Installer
UninstallAppTitle=Stream-IO Uninstaller
UninstallAppFullTitle=Stream-IO Uninstaller
WelcomeLabel1=Install Stream I/O {#KitRole}
#if KitRole == "Host"
WelcomeLabel2=Use Host on the gaming PC that sends the stream. Install Laptop on the other PC.%n%nThis unsigned preview installs for your Windows account only. It does not pair devices or start a stream.
#else
WelcomeLabel2=Use Laptop on the PC where you watch the stream. Install Host on the gaming PC.%n%nThis unsigned preview installs for your Windows account only. It does not pair devices or start a stream.
#endif
WizardInfoBefore=Before you install {#KitRole}
InfoBeforeLabel=Check the release and read the steps for both PCs.
WizardReady=Install {#KitRole} for this account?
ReadyLabel1=[name/ver]
WizardInstalling=Installing Stream I/O {#KitRole}
ExitSetupTitle=Stream-IO Installer
ExitSetupMessage=Cancel the {#KitRole} installation?%n%nYou can run Stream-IO Installer again later.
FinishedHeadingLabel=Stream I/O {#KitRole} installed
FinishedLabel=Open Start Here in the Stream IO {#KitRole} folder of the Start menu.%n%nVerify the installed files before opening First Run on both PCs.
ConfirmUninstall=Remove %1 and its shortcuts for this Windows account?%n%nPairing credentials and approvals will stay on this PC. Removal does not revoke trust.%n%nRetiring a device? Choose No and revoke pairing on both PCs in Review pairing first.
WizardUninstalling=Removing Stream I/O {#KitRole}
UninstalledAll=%1 was removed. Local pairing credentials and approvals were kept.
UninstalledMost=Some %1 files could not be removed. Local pairing credentials and approvals were kept.

[Files]
; Only literal Source entries generated from the validated role inventory.
#include "payload.iss"

; Before the branded launcher, this role's Start shortcut went straight
; to Inno's uninstaller. Leave the other role and all other files alone.
[InstallDelete]
Type: files; Name: "{userprograms}\Stream IO {#KitRole}\Uninstall Stream IO {#KitRole}.lnk"

[Icons]
Name: "{userprograms}\Stream IO {#KitRole}\First Run"; Filename: "{app}\stream-io-first-run.exe"; WorkingDir: "{app}"
Name: "{userprograms}\Stream IO {#KitRole}\Start Here"; Filename: "{app}\Start-Here.txt"; WorkingDir: "{app}"
Name: "{userprograms}\Stream IO {#KitRole}\Stream-IO Uninstaller"; Filename: "{app}\Stream-IO Uninstaller.exe"; WorkingDir: "{app}"
