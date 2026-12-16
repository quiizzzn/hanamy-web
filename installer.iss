; Установщик Hanamy Web. Собирается командой build.ps1 -Installer
#define Name "Hanamy Web"
#define Version "2.1.1"

[Setup]
AppId={{7C0E6C0B-5B5E-4E0C-9C43-2B7B6A1D8F52}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
DefaultDirName={autopf}\{#Name}
DefaultGroupName={#Name}
DisableProgramGroupPage=yes
DisableDirPage=auto
; Ставится для текущего пользователя, права администратора не нужны.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
OutputDir=dist
OutputBaseFilename=HanamyWeb-Setup
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\HanamyWeb.exe
UninstallDisplayName={#Name}
WizardStyle=modern
WizardImageFile=assets\wizard.png
WizardSmallImageFile=assets\wizard-small.png
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "autostart"; Description: "Запускать вместе с Windows"
Name: "wallpaper"; Description: "Поставить фон Hanamy вместо обоев Windows (прежние вернутся при удалении)"
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; Flags: unchecked

[Files]
Source: "app\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\HanamyWeb.exe"; AppUserModelID: "Hanamy.Web"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\HanamyWeb.exe"; AppUserModelID: "Hanamy.Web"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#Name}"; ValueData: """{app}\HanamyWeb.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\HanamyWeb.exe"; Parameters: "--wallpaper on"; Tasks: wallpaper; Flags: runhidden
Filename: "{app}\HanamyWeb.exe"; Description: "Запустить {#Name}"; Flags: nowait postinstall

[UninstallRun]
Filename: "{app}\HanamyWeb.exe"; Parameters: "--quit"; RunOnceId: "quit"; Flags: runhidden
Filename: "{app}\HanamyWeb.exe"; Parameters: "--taskbar reset"; RunOnceId: "taskbar"; Flags: runhidden
Filename: "{app}\HanamyWeb.exe"; Parameters: "--wallpaper off"; RunOnceId: "wallpaper"; Flags: runhidden

[Code]
// Обновление поверх работающей программы: сначала просим её закрыться.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\HanamyWeb.exe')) then
    Exec(ExpandConstant('{app}\HanamyWeb.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
