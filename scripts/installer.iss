#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef PackageRoot
  #error PackageRoot is required
#endif
#ifndef OutputRoot
  #error OutputRoot is required
#endif

[Setup]
AppId={{1322DAA9-5504-4921-9C0E-0465823F048C}
AppName=Shelly
AppVersion={#AppVersion}
AppPublisher=WEP-56
AppPublisherURL=https://github.com/WEP-56/shelly-ssh
DefaultDirName={localappdata}\Programs\Shelly
DefaultGroupName=Shelly
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputRoot}
OutputBaseFilename=shelly-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile={#PackageRoot}\LICENSE
UninstallDisplayIcon={app}\shelly.exe
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#PackageRoot}\*"; DestDir: "{app}"; Excludes: "data"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Shelly"; Filename: "{app}\shelly.exe"
Name: "{autodesktop}\Shelly"; Filename: "{app}\shelly.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\shelly.exe"; Description: "Launch Shelly"; Flags: nowait postinstall skipifsilent

[Code]
// Remove only Run values pointing to this exact installation. Profile data stays.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Names: TArrayOfString;
  I: Integer;
  Value, Prefix: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    Prefix := '"' + ExpandConstant('{app}\shelly.exe') + '" --background --data-dir ';
    if RegGetValueNames(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', Names) then
      for I := 0 to GetArrayLength(Names) - 1 do
        if Pos('Shelly-', Names[I]) = 1 then
          if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', Names[I], Value) then
            if CompareText(Copy(Value, 1, Length(Prefix)), Prefix) = 0 then
              RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', Names[I]);
  end;
end;
