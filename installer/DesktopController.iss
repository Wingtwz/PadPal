; Build with scripts/Package.ps1.
[Setup]
; Keep the original identity so future updates can recognize existing installations.
AppId=DesktopControllerAlpha
AppName=Desktop Controller
AppVersion={#ReleaseVersion}
SetupMutex=Global\DesktopController.Install
CloseApplications=yes
CloseApplicationsFilter=DesktopController.exe,DesktopController.dll
RestartApplications=no
DefaultDirName={autopf}\Desktop Controller
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputBaseFilename=DesktopController-{#ReleaseVersion}-x64
SetupIconFile=..\src\manager\Assets\DesktopController.ico
UninstallDisplayIcon={app}\DesktopController.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Existing=Comprueba la ruta de instalación y que no haya otra copia de Desktop Controller instalada.
en.Existing=Check the installation path and make sure no other copy of Desktop Controller is installed.
es.AgentRunning=El agente de Desktop Controller sigue activo. Haz clic derecho en su icono del área de notificación, selecciona «Detener agente» y vuelve a intentarlo.
en.AgentRunning=The Desktop Controller agent is still running. Right-click its notification area icon, select “Stop agent”, then try again.
es.UpgradeError=No se pudo completar la actualización de Desktop Controller.
en.UpgradeError=Desktop Controller could not be updated.
es.RecoveryError=No se pudo completar la recuperación. Conserva la carpeta Data y su copia UpgradeBackup.
en.RecoveryError=Recovery could not finish. Keep the Data folder and its UpgradeBackup copy.
es.Runtime=No se pudo instalar .NET Desktop Runtime 10 x64.
en.Runtime=Could not install .NET Desktop Runtime 10 x64.
es.RemoveService=¿Quieres conservar el perfil para la próxima instalación? Se eliminarán el servicio y la copia personalizada de SDL.
en.RemoveService=Keep your profile for the next installation? The service and custom SDL copy will be removed.
es.RemoveError=No se pudo verificar o quitar el servicio. Se conserva la aplicación.
en.RemoveError=Could not verify or remove the service. The application will be kept.

es.SetupServiceError=No se pudo registrar el servicio de Desktop Controller.
en.SetupServiceError=Could not register the Desktop Controller service.

[Files]
Source: "{#Payload}\desktop-controller-agent.exe"; DestName: "update-helper.exe"; Flags: dontcopy
Source: "{#DesktopRuntime}"; DestName: "runtime.exe"; Flags: dontcopy noencryption nocompression
Source: "{#Payload}\DesktopController.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\DesktopController.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\DesktopController.deps.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\DesktopController.runtimeconfig.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\desktop-controller-agent.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\desktop-controller-service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\Fonts\OFL.txt"; DestDir: "{app}\Fonts"; Flags: ignoreversion
Source: "{#Payload}\SDL\SDL3.dll"; DestDir: "{app}\SDL"; Flags: ignoreversion
Source: "{#Payload}\SDL\LICENSE.txt"; DestDir: "{app}\SDL"; Flags: ignoreversion; AfterInstall: ActivateUpdate

[UninstallDelete]
Type: dirifempty; Name: "{app}\Fonts"
Type: dirifempty; Name: "{app}\SDL"
Type: dirifempty; Name: "{app}"

[Icons]
Name: "{autoprograms}\Desktop Controller"; Filename: "{app}\DesktopController.exe"

[Run]
Filename: "{app}\DesktopController.exe"; Description: "{cm:LaunchProgram,Desktop Controller}"; Flags: postinstall nowait skipifsilent runasoriginaluser; Check: IsFreshInstall

[Code]
const
  ServiceKey = 'SYSTEM\CurrentControlSet\Services\DesktopController';
  UninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\DesktopControllerAlpha_is1';
var
  Updating, Prepared, Activated, Committed, Extracted: Boolean;

function IsFreshInstall: Boolean;
begin
  Result := not Updating;
end;

function UpdateHelper(Action: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{tmp}\update-helper.exe'), '--manage-editor upgrade-' + Action,
    ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

procedure VerifyPayload(Name, Expected: String);
begin
  if CompareText(GetSHA256OfFile(ExpandConstant('{app}\') + Name), Expected) <> 0 then
    RaiseException(CustomMessage('UpgradeError') + ' ' + Name);
end;

function AgentRunning: Boolean;
begin
  Result := CheckForMutexes('Local\DesktopController.ResidentAgent');
end;

procedure ActivateUpdate;
begin
  if not Prepared then Exit;
  VerifyPayload('DesktopController.exe', '{#GetSHA256OfFile(Payload + "\DesktopController.exe")}');
  VerifyPayload('DesktopController.dll', '{#GetSHA256OfFile(Payload + "\DesktopController.dll")}');
  VerifyPayload('DesktopController.deps.json', '{#GetSHA256OfFile(Payload + "\DesktopController.deps.json")}');
  VerifyPayload('DesktopController.runtimeconfig.json', '{#GetSHA256OfFile(Payload + "\DesktopController.runtimeconfig.json")}');
  VerifyPayload('desktop-controller-agent.exe', '{#GetSHA256OfFile(Payload + "\desktop-controller-agent.exe")}');
  VerifyPayload('desktop-controller-service.exe', '{#GetSHA256OfFile(Payload + "\desktop-controller-service.exe")}');
  VerifyPayload('SDL\SDL3.dll', '{#GetSHA256OfFile(Payload + "\SDL\SDL3.dll")}');
  VerifyPayload('SDL\LICENSE.txt', '{#GetSHA256OfFile(Payload + "\SDL\LICENSE.txt")}');
  VerifyPayload('Fonts\OFL.txt', '{#GetSHA256OfFile(Payload + "\Fonts\OFL.txt")}');
  { An independent agent may have started while Setup copied the files. }
  if AgentRunning then RaiseException(CustomMessage('AgentRunning'));
  if Updating then Activated := UpdateHelper('activate')
  else Activated := UpdateHelper('activate-new');
  if not Activated then RaiseException(CustomMessage('UpgradeError'));
end;

procedure DeinitializeSetup;
begin
  if Prepared and not Committed then begin
    if not UpdateHelper('rollback') then
      SuppressibleMsgBox(CustomMessage('RecoveryError'), mbError, MB_OK, IDOK);
  end;
end;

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
  ExistingDir: String;
begin
  Result := CustomMessage('Existing');
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{autopf}\Desktop Controller')) <> 0 then Exit;
  if RegQueryStringValue(HKLM64, UninstallKey, 'Inno Setup: App Path', ExistingDir)
    and (ExistingDir <> '') and (CompareText(RemoveBackslashUnlessRoot(ExistingDir), ExpandConstant('{app}')) <> 0)
    and FileExists(AddBackslash(ExistingDir) + 'DesktopController.exe') then Exit;
  Updating := RegKeyExists(HKLM64, ServiceKey);
  if not HasDesktopRuntime then begin
    Result := CustomMessage('Runtime');
    if not FileExists(ExpandConstant('{tmp}\runtime.exe')) then ExtractTemporaryFile('runtime.exe');
    if not Exec(ExpandConstant('{tmp}\runtime.exe'), '/install /quiet /norestart', '',
      SW_HIDE, ewWaitUntilTerminated, Code) then Exit;
    if Code = 3010 then NeedsRestart := True
    else if Code <> 0 then Exit;
  end;
  if not Prepared then begin
    if not Extracted then begin
      ExtractTemporaryFile('update-helper.exe');
      Extracted := True;
    end;
    Result := CustomMessage('UpgradeError');
    if Updating then Prepared := UpdateHelper('prepare')
    else Prepared := UpdateHelper('prepare-new');
    if not Prepared then Exit;
  end;
  { Prepare stops the managed agent. On retry, keep the original service snapshot. }
  if AgentRunning then begin
    Result := CustomMessage('AgentRunning');
    Exit;
  end;
  Result := '';
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Code: Integer;
begin
  if Step <> ssPostInstall then Exit;
  if not Activated then RaiseException(CustomMessage('UpgradeError'));
  if not Updating then begin
    if not Exec(ExpandConstant('{app}\desktop-controller-agent.exe'), '--manage-editor setup',
      ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      RaiseException(CustomMessage('SetupServiceError'));
  end;
  Committed := True;
  if not UpdateHelper('finish') then Log('Update backup retained');
end;

function RemoveOwnedService(KeepProfile: Boolean): Boolean;
var
  Command, Folder, Arguments: String;
  PathBytes: AnsiString;
  Code, EndQuote: Integer;
begin
  Result := False;
  if not RegQueryStringValue(HKLM64, ServiceKey, 'ImagePath', Command) then Exit;
  EndQuote := Pos('" --launch-agent ', Command);
  if (EndQuote < 3) or (Command[1] <> '"') then Exit;
  Folder := ExtractFileDir(Copy(Command, 2, EndQuote - 2));
  if CompareText(Folder, ExpandConstant('{app}')) <> 0 then Exit;
  if not LoadStringFromFile(Folder + '\Data\ConfiguratorPath.txt', PathBytes) then Exit;
  if CompareText(UTF8Decode(PathBytes), ExpandConstant('{app}\DesktopController.exe')) <> 0 then Exit;
  Arguments := '--unregister-service';
  if KeepProfile then Arguments := '--manage-editor uninstall-keep-profile';
  if not Exec(ExpandConstant('{app}\desktop-controller-agent.exe'), Arguments,
    ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) then Exit;
  Result := Code = 0;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Choice: Integer;
begin
  if (Step <> usUninstall) or not RegKeyExists(HKLM64, ServiceKey) then Exit;
  Choice := SuppressibleMsgBox(CustomMessage('RemoveService'), mbConfirmation, MB_YESNOCANCEL, IDYES);
  if Choice = IDCANCEL then Abort;
  if not RemoveOwnedService(Choice = IDYES) then begin
    MsgBox(CustomMessage('RemoveError'), mbError, MB_OK);
    Abort;
  end;
end;
