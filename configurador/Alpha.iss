; Compilar mediante Empaquetar.ps1. Solo instalaciones nuevas.
[Setup]
AppId=DesktopControllerAlpha
AppName=Desktop Controller
AppVersion=0.1.0-alpha.1
DefaultDirName={autopf}\Desktop Controller Alpha
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputBaseFilename=DesktopController-0.1.0-alpha.1-x64
SetupIconFile=Assets\DesktopController.ico
UninstallDisplayIcon={app}\DesktopController.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Existing=Ya existe una instalación de Desktop Controller. Esta Alpha solo admite instalaciones nuevas.
en.Existing=Desktop Controller is already installed. This Alpha is for new installations only.
es.Runtime=No se pudo instalar .NET Desktop Runtime 10 x64.
en.Runtime=Could not install .NET Desktop Runtime 10 x64.
es.RemoveService=La desinstalación eliminará el servicio, su perfil y la copia de SDL. ¿Continuar?
en.RemoveService=Uninstalling will remove the service, its profile and the SDL copy. Continue?
es.RemoveError=No se pudo verificar o quitar el servicio. Se conserva la aplicación.
en.RemoveError=Could not verify or remove the service. The application will be kept.

[Files]
Source: "{#DesktopRuntime}"; DestName: "runtime.exe"; Flags: dontcopy noencryption nocompression
Source: "{#Payload}\DesktopController.exe"; DestDir: "{app}"
Source: "{#Payload}\DesktopController.dll"; DestDir: "{app}"
Source: "{#Payload}\DesktopController.deps.json"; DestDir: "{app}"
Source: "{#Payload}\DesktopController.runtimeconfig.json"; DestDir: "{app}"
Source: "{#Payload}\desktop-controller-agent.exe"; DestDir: "{app}"
Source: "{#Payload}\desktop-controller-service.exe"; DestDir: "{app}"
Source: "{#Payload}\Abrir.ps1"; DestDir: "{app}"
Source: "{#Payload}\Fonts\OFL.txt"; DestDir: "{app}\Fonts"
Source: "{#Payload}\SDL\SDL3.dll"; DestDir: "{app}\SDL"
Source: "{#Payload}\SDL\LICENSE.txt"; DestDir: "{app}\SDL"

[Icons]
Name: "{autoprograms}\Desktop Controller"; Filename: "{app}\DesktopController.exe"

[Run]
Filename: "{app}\DesktopController.exe"; Description: "{cm:LaunchProgram,Desktop Controller}"; Flags: postinstall nowait skipifsilent runasoriginaluser

[Code]
const
  ServiceKey = 'SYSTEM\CurrentControlSet\Services\DesktopController';

function HasDesktopRuntime: Boolean;
var
  Versions: TArrayOfString;
  I: Integer;
  V: String;
begin
  Result := False;
  if RegGetValueNames(HKLM32, 'SOFTWARE\dotnet\Setup\InstalledVersions\x64\sharedfx\Microsoft.WindowsDesktop.App', Versions) then
    for I := 0 to GetArrayLength(Versions) - 1 do begin
      V := Versions[I];
      if (Pos('10.0.', V) = 1) and (StrToIntDef(Copy(V, 6, Length(V)), -1) >= 16) then begin
        Result := True;
        Exit;
      end;
    end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := CustomMessage('Existing');
  if (CompareText(ExpandConstant('{app}'), ExpandConstant('{autopf}\Desktop Controller Alpha')) <> 0)
    or RegKeyExists(HKLM64, ServiceKey) or DirExists(ExpandConstant('{app}')) then Exit;
  if not HasDesktopRuntime then begin
    Result := CustomMessage('Runtime');
    ExtractTemporaryFile('runtime.exe');
    if not Exec(ExpandConstant('{tmp}\runtime.exe'), '/install /quiet /norestart', '',
      SW_HIDE, ewWaitUntilTerminated, Code) then Exit;
    if Code = 3010 then NeedsRestart := True
    else if Code <> 0 then Exit;
  end;
  Result := '';
end;

function RemoveOwnedService: Boolean;
var
  Command, Folder: String;
  PathBytes: AnsiString;
  Code, EndQuote: Integer;
begin
  Result := False;
  if not RegQueryStringValue(HKLM64, ServiceKey, 'ImagePath', Command) then Exit;
  EndQuote := Pos('" --launch-agent ', Command);
  if (EndQuote < 3) or (Command[1] <> '"') then Exit;
  Folder := ExtractFileDir(Copy(Command, 2, EndQuote - 2));
  if not LoadStringFromFile(Folder + '\ConfiguratorPath.txt', PathBytes) then Exit;
  if CompareText(UTF8Decode(PathBytes), ExpandConstant('{app}\Abrir.ps1')) <> 0 then Exit;
  if not Exec(ExpandConstant('{app}\desktop-controller-agent.exe'), '--unregister-service',
    ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) then Exit;
  Result := Code = 0;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step <> usUninstall) or not RegKeyExists(HKLM64, ServiceKey) then Exit;
  if SuppressibleMsgBox(CustomMessage('RemoveService'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) <> IDYES then Abort;
  if not RemoveOwnedService then begin
    MsgBox(CustomMessage('RemoveError'), mbError, MB_OK);
    Abort;
  end;
end;
