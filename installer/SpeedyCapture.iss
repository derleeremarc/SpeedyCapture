; Inno-Setup-Skript für SpeedyCapture
; Bauen: build-installer.ps1 im Projektordner ausführen

#define AppName "SpeedyCapture"
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#define AppExe "SpeedyCapture.exe"

[Setup]
AppId={{C3A1E7D2-5B84-4F0E-9D6A-2E7F41B8C953}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=SpeedyCapture
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Standard: nur für den aktuellen Benutzer (kein Administrator nötig)
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\speedycapture.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
OutputDir=..\dist
OutputBaseFilename=SpeedyCapture-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ShowLanguageDialog=auto
CloseApplications=force
RestartApplications=no

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
de.DesktopIcon=Verknüpfung auf dem &Desktop erstellen
en.DesktopIcon=Create a &desktop shortcut
de.ExtraIcons=Zusätzliche Verknüpfungen:
en.ExtraIcons=Additional shortcuts:
de.Autostart=Mit &Windows starten (läuft im Hintergrund, Tray-Symbol)
en.Autostart=Start with &Windows (runs in the background, tray icon)
de.Startup=Start:
en.Startup=Startup:
de.LaunchNow=SpeedyCapture jetzt starten
en.LaunchNow=Launch SpeedyCapture now

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"; GroupDescription: "{cm:Startup}"
Name: "desktopicon"; Description: "{cm:DesktopIcon}"; GroupDescription: "{cm:ExtraIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Autostart (gleicher Eintrag, den auch die Einstellungen im Programm setzen)
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"" --background"; Flags: uninsdeletevalue; Tasks: autostart
; App Paths (Start → "SpeedyCapture")
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExe}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchNow}"; Flags: postinstall nowait skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/IM {#AppExe} /F"; Flags: runhidden; RunOnceId: "StopSpeedyCapture"

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\SpeedyCapture"
Type: filesandordirs; Name: "{userappdata}\SpeedyCapture"

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { Autostart auch entfernen, wenn er im Programm eingeschaltet wurde }
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'SpeedyCapture');
    { Druck-Taste wieder dem Windows-Snipping-Tool überlassen (Windows-Standard) }
    RegDeleteValue(HKCU, 'Control Panel\Keyboard', 'PrintScreenKeyForSnippingEnabled');
  end;
end;
