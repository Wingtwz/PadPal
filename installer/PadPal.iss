; Build with scripts/Package.ps1.
[Setup]
; Keep this ID stable across PadPal releases.
AppId=PadPal
AppName={#ProductName}
AppVersion={#ReleaseVersion}
SetupMutex=Global\PadPal.Install
CloseApplications=yes
CloseApplicationsFilter=PadPal.exe,PadPal.dll
RestartApplications=no
DefaultDirName={autopf}\PadPal
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputBaseFilename={#ProductName}-{#ReleaseVersion}-x64
SetupIconFile=..\src\manager\Assets\PadPal.ico
UninstallDisplayIcon={app}\PadPal.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.RuntimeTerms=Al pulsar «Instalar», aceptas las <a id="terms">condiciones de licencia de Microsoft .NET</a>.
en.RuntimeTerms=By clicking Install, you accept the <a id="terms">Microsoft .NET license terms</a>.
es.Changelog=Historial de cambios (en inglés)
en.Changelog=Changelog
es.Existing=Comprueba la ruta de instalación y que no haya otra copia de {#ProductName} instalada.
en.Existing=Check the installation path and make sure no other copy of {#ProductName} is installed.
es.AgentRunning=El agente de {#ProductName} sigue activo. Haz clic derecho en su icono del área de notificación, selecciona «Detener {#ProductName}» y vuelve a intentarlo.
en.AgentRunning=The {#ProductName} agent is still running. Right-click its notification area icon, select “Stop {#ProductName}”, then try again.
es.UpgradeError=No se pudo completar la actualización de {#ProductName}.
en.UpgradeError={#ProductName} could not be updated.
es.RecoveryError=No se pudo completar la recuperación. Conserva la carpeta Data y su copia UpgradeBackup.
en.RecoveryError=Recovery could not finish. Keep the Data folder and its UpgradeBackup copy.
es.Runtime=No se pudo instalar .NET Desktop Runtime 10 x64.
en.Runtime=Could not install .NET Desktop Runtime 10 x64.
es.RemoveService=¿Quieres conservar el perfil para la próxima instalación? Se eliminarán el servicio y la copia personalizada de SDL.
en.RemoveService=Keep your profile for the next installation? The service and custom SDL copy will be removed.
es.RemoveError=No se pudo verificar o quitar el servicio. Se conserva la aplicación.
en.RemoveError=Could not verify or remove the service. The application will be kept.

es.SetupServiceError=No se pudo registrar el servicio de {#ProductName}.
en.SetupServiceError=Could not register the {#ProductName} service.

[Files]
Source: "DotNet-Licenses.txt"; Flags: dontcopy
Source: "{#Payload}\Changelog.txt"; Flags: dontcopy
Source: "{#Payload}\PadPal-Agent.exe"; DestName: "PadPal-UpdateHelper.exe"; Flags: dontcopy
Source: "{#DesktopRuntime}"; DestName: "runtime.exe"; Flags: dontcopy noencryption nocompression
Source: "{#Payload}\PadPal.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\PadPal.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\PadPal.deps.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\PadPal.runtimeconfig.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\PadPal-Agent.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\PadPal-Service.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\SDL\SDL3.dll"; DestDir: "{app}\SDL"; Flags: ignoreversion
Source: "{#Payload}\Licenses\PadPal.txt"; DestDir: "{app}\Licenses"; Flags: ignoreversion
Source: "{#Payload}\Licenses\Geom.txt"; DestDir: "{app}\Licenses"; Flags: ignoreversion
Source: "{#Payload}\Licenses\SDL3.txt"; DestDir: "{app}\Licenses"; Flags: ignoreversion
Source: "{#Payload}\Licenses\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}\Licenses"; Flags: ignoreversion; AfterInstall: ActivateUpdate

[UninstallDelete]
Type: dirifempty; Name: "{app}\Licenses"
Type: dirifempty; Name: "{app}\SDL"
Type: dirifempty; Name: "{app}"

[Icons]
Name: "{autoprograms}\{#ProductName}"; Filename: "{app}\PadPal.exe"

[Run]
Filename: "{app}\PadPal.exe"; Description: "{cm:LaunchProgram,{#ProductName}}"; Flags: postinstall nowait skipifsilent runasoriginaluser; Check: IsFreshInstall

[Code]
const
  ServiceKey = 'SYSTEM\CurrentControlSet\Services\PadPal';
  UninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PadPal_is1';
var
  Updating, Prepared, Activated, Committed, Extracted: Boolean;

procedure ShowRuntimeTerms(Sender: TObject; const Link: string; LinkType: TSysLinkType);
var
  Dialog: TSetupForm;
  Terms: TNewMemo;
  CloseButton: TNewButton;
begin
  if not FileExists(ExpandConstant('{tmp}\DotNet-Licenses.txt')) then
    ExtractTemporaryFile('DotNet-Licenses.txt');
  Dialog := CreateCustomForm(WizardForm.ClientWidth, WizardForm.ClientHeight, False, True);
  try
    Dialog.Caption := 'Microsoft .NET';
    CloseButton := TNewButton.Create(Dialog);
    CloseButton.Parent := Dialog;
    CloseButton.Caption := SetupMessage(msgButtonOK);
    CloseButton.SetBounds(Dialog.ClientWidth - WizardForm.NextButton.Width - ScaleX(16),
      Dialog.ClientHeight - WizardForm.NextButton.Height - ScaleY(16),
      WizardForm.NextButton.Width, WizardForm.NextButton.Height);
    CloseButton.ModalResult := mrOk;
    CloseButton.Cancel := True;
    CloseButton.Default := True;
    Terms := TNewMemo.Create(Dialog);
    Terms.Parent := Dialog;
    Terms.SetBounds(ScaleX(16), ScaleY(16), Dialog.ClientWidth - ScaleX(32),
      CloseButton.Top - ScaleY(32));
    Terms.ReadOnly := True;
    Terms.ScrollBars := ssVertical;
    Terms.Lines.LoadFromFile(ExpandConstant('{tmp}\DotNet-Licenses.txt'));
    Dialog.ShowModal;
  finally
    Dialog.Free;
  end;
end;

procedure InitializeWizard;
var
  Notice: TNewLinkLabel;
begin
  Notice := TNewLinkLabel.Create(WizardForm);
  Notice.AutoSize := False;
  Notice.Caption := CustomMessage('RuntimeTerms');
  Notice.OnLinkClick := @ShowRuntimeTerms;
  Notice.Parent := WizardForm.ReadyPage;
  Notice.Left := WizardForm.ReadyMemo.Left;
  Notice.Width := WizardForm.ReadyMemo.Width;
  Notice.AdjustHeight;
  Notice.Top := WizardForm.ReadyMemo.Top + WizardForm.ReadyMemo.Height - Notice.Height;
  WizardForm.ReadyMemo.Height := Notice.Top - WizardForm.ReadyMemo.Top - ScaleY(8);
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo,
  MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  History: TStringList;
begin
  Result := '';
  if WizardSilent then Exit;
  if not FileExists(ExpandConstant('{tmp}\Changelog.txt')) then
    ExtractTemporaryFile('Changelog.txt');
  History := TStringList.Create;
  try
    History.LoadFromFile(ExpandConstant('{tmp}\Changelog.txt'));
    Result := CustomMessage('Changelog') + '  -  {#ProductName} {#ReleaseVersion}' +
      NewLine + NewLine + History.Text;
  finally
    History.Free;
  end;
end;

function IsFreshInstall: Boolean;
begin
  Result := not Updating;
end;

function UpdateHelper(Action: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{tmp}\PadPal-UpdateHelper.exe'), '--manage-editor upgrade-' + Action,
    ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

procedure VerifyPayload(Name, Expected: String);
begin
  if CompareText(GetSHA256OfFile(ExpandConstant('{app}\') + Name), Expected) <> 0 then
    RaiseException(CustomMessage('UpgradeError') + ' ' + Name);
end;

function AgentRunning: Boolean;
begin
  Result := CheckForMutexes('Local\PadPal.ResidentAgent');
end;

procedure ActivateUpdate;
begin
  if not Prepared then Exit;
  VerifyPayload('PadPal.exe', '{#GetSHA256OfFile(Payload + "\PadPal.exe")}');
  VerifyPayload('PadPal.dll', '{#GetSHA256OfFile(Payload + "\PadPal.dll")}');
  VerifyPayload('PadPal.deps.json', '{#GetSHA256OfFile(Payload + "\PadPal.deps.json")}');
  VerifyPayload('PadPal.runtimeconfig.json', '{#GetSHA256OfFile(Payload + "\PadPal.runtimeconfig.json")}');
  VerifyPayload('PadPal-Agent.exe', '{#GetSHA256OfFile(Payload + "\PadPal-Agent.exe")}');
  VerifyPayload('PadPal-Service.exe', '{#GetSHA256OfFile(Payload + "\PadPal-Service.exe")}');
  VerifyPayload('SDL\SDL3.dll', '{#GetSHA256OfFile(Payload + "\SDL\SDL3.dll")}');
  VerifyPayload('Licenses\PadPal.txt', '{#GetSHA256OfFile(Payload + "\Licenses\PadPal.txt")}');
  VerifyPayload('Licenses\Geom.txt', '{#GetSHA256OfFile(Payload + "\Licenses\Geom.txt")}');
  VerifyPayload('Licenses\SDL3.txt', '{#GetSHA256OfFile(Payload + "\Licenses\SDL3.txt")}');
  VerifyPayload('Licenses\THIRD-PARTY-NOTICES.txt', '{#GetSHA256OfFile(Payload + "\Licenses\THIRD-PARTY-NOTICES.txt")}');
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
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{autopf}\PadPal')) <> 0 then Exit;
  if RegQueryStringValue(HKLM64, UninstallKey, 'Inno Setup: App Path', ExistingDir)
    and (ExistingDir <> '') and (CompareText(RemoveBackslashUnlessRoot(ExistingDir), ExpandConstant('{app}')) <> 0)
    and FileExists(AddBackslash(ExistingDir) + 'PadPal.exe') then Exit;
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
      ExtractTemporaryFile('PadPal-UpdateHelper.exe');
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
    if not Exec(ExpandConstant('{app}\PadPal-Agent.exe'), '--manage-editor setup',
      ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
      RaiseException(CustomMessage('SetupServiceError'));
  end;
  Committed := True;
  if not UpdateHelper('finish') then Log('Update backup retained');
end;

function RemoveOwnedService(KeepProfile: Boolean): Boolean;
var
  Command, Folder, Arguments: String;
  Code, EndQuote: Integer;
begin
  Result := False;
  if not RegQueryStringValue(HKLM64, ServiceKey, 'ImagePath', Command) then Exit;
  EndQuote := Pos('" --launch-agent ', Command);
  if (EndQuote < 3) or (Command[1] <> '"') then Exit;
  Folder := ExtractFileDir(Copy(Command, 2, EndQuote - 2));
  if CompareText(Folder, ExpandConstant('{app}')) <> 0 then Exit;
  if CompareText(Copy(Command, 2, EndQuote - 2), ExpandConstant('{app}\PadPal-Service.exe')) <> 0 then Exit;
  Arguments := '--unregister-service';
  if KeepProfile then Arguments := '--manage-editor uninstall-keep-profile';
  if not Exec(ExpandConstant('{app}\PadPal-Agent.exe'), Arguments,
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
