[CmdletBinding()]
param(
    [string] $SdlPath,
    [string] $Profile,
    [switch] $SuspendDesktop,
    [switch] $ValidateOnly,
    [switch] $Managed,
    [ValidateRange(0, 86400)]
    [int] $Seconds = 0
)

$ErrorActionPreference = 'Stop'
if (-not $Profile) { $Profile = Join-Path $PSScriptRoot 'GameSir.xml' }
if (-not $ValidateOnly -and -not $SdlPath) { throw 'Indica la ruta de SDL3.dll con -SdlPath.' }

. (Join-Path $PSScriptRoot 'Compilar.ps1')
$profilePath = (Get-Item -LiteralPath $Profile).FullName
if ($ValidateOnly) {
    [DesktopController.Agent.ControllerDiagnostic]::ValidateAgentProfile($profilePath)
    return
}
$dll = Get-Item -LiteralPath $SdlPath
if ($dll.PSIsContainer -or $dll.Extension -ne '.dll') {
    throw 'Indica la ruta de un archivo DLL de SDL3.'
}
$tray = $null
$trayRunspace = $null
$trayInvocation = $null
$shutdown = $null
try {
    if ($Managed) {
        $shutdown = [Threading.ManualResetEvent]::new($false)
        $trayRunspace = [RunspaceFactory]::CreateRunspace()
        $trayRunspace.ApartmentState = 'STA'
        $trayRunspace.ThreadOptions = 'ReuseThread'
        $trayRunspace.Open()
        $tray = [PowerShell]::Create()
        $tray.Runspace = $trayRunspace
        $shellName = if ($PSVersionTable.PSEdition -eq 'Desktop') { 'powershell.exe' } else { 'pwsh.exe' }
        $strings = Import-PowerShellDataFile -LiteralPath (Join-Path $PSScriptRoot 'lang/en.psd1')
        [void]$tray.AddCommand((Join-Path $PSScriptRoot 'Bandeja.ps1')).
            AddArgument((Join-Path $PSScriptRoot 'Configurador.ps1')).
            AddArgument((Join-Path $PSHOME $shellName)).
            AddArgument($dll.FullName).
            AddArgument($profilePath).
            AddArgument([DesktopController.Agent.ControllerDiagnostic]::ManagedStopName).
            AddArgument($shutdown).
            AddArgument($strings)
        $trayInvocation = $tray.BeginInvoke()
    }
    [DesktopController.Agent.ControllerDiagnostic]::RunAgent(
        $dll.FullName, $profilePath, $SuspendDesktop.IsPresent, $Seconds, $Managed.IsPresent, $PSCommandPath)
} finally {
    if ($shutdown) { [void]$shutdown.Set() }
    if ($trayInvocation) {
        if (-not $trayInvocation.AsyncWaitHandle.WaitOne(1500)) { $tray.Stop() }
        try { [void]$tray.EndInvoke($trayInvocation) }
        catch { [Console]::Error.WriteLine("Notification area: " + $_.Exception.GetBaseException().Message) }
    }
    if ($tray) { $tray.Dispose() }
    if ($trayRunspace) { $trayRunspace.Dispose() }
    if ($shutdown) { $shutdown.Dispose() }
}
