[CmdletBinding()]
param(
    [switch] $SignIn,
    [switch] $OpenConfigurator,
    [string] $SignInSdlPath,
    [string] $SignInProfile
)

function Get-AgentPowerShell {
    $name = if ($PSVersionTable.PSEdition -eq 'Desktop') { 'powershell.exe' } else { 'pwsh.exe' }
    return Join-Path $PSHOME $name
}

function Start-AgentConfigurator([string] $File, [string] $PowerShellPath, [string] $SdlPath, [string] $Profile) {
    $arguments = '-NoProfile -STA -File "{0}"' -f $File
    if ($SdlPath) { $arguments += ' -SdlPath "{0}"' -f $SdlPath }
    if ($Profile) { $arguments += ' -Profile "{0}"' -f $Profile }
    $launch = [Diagnostics.ProcessStartInfo]::new($PowerShellPath, $arguments)
    $launch.UseShellExecute = $false
    $launch.CreateNoWindow = $true
    $launch.WorkingDirectory = [IO.Path]::GetDirectoryName($File)
    return [Diagnostics.Process]::Start($launch)
}

function Start-ManagedAgentProcess([string] $SdlPath, [string] $Profile, [string] $LogDirectory) {
    [void][IO.Directory]::CreateDirectory($LogDirectory)
    $hostPath = Get-AgentPowerShell
    $native = @(
        (Join-Path $PSScriptRoot 'desktop-controller-agent.exe')
        (Join-Path (Split-Path -Parent $PSScriptRoot) 'agent-rust\target\release\desktop-controller-agent.exe')
    ) | Where-Object { [IO.File]::Exists($_) } | Select-Object -First 1
    if ($native) {
        $executable = $native
        $arguments = '--profile "{0}" --sdl "{1}" --configurator "{2}" --powershell "{3}"' -f
            $Profile, $SdlPath, (Join-Path $PSScriptRoot 'Configurador.ps1'), $hostPath
    } else {
        $executable = $hostPath
        $arguments = '-NoProfile -File "{0}" -Managed -SdlPath "{1}" -Profile "{2}"' -f
            (Join-Path $PSScriptRoot 'Agente.ps1'), $SdlPath, $Profile
    }
    Start-Process -FilePath $executable -ArgumentList $arguments -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $LogDirectory 'agente.log') `
        -RedirectStandardError (Join-Path $LogDirectory 'agente-error.log')
}

function Get-RecordedAgentProcess([string] $LogPath) {
    $header = Get-Content -LiteralPath $LogPath -TotalCount 2 -ErrorAction SilentlyContinue
    if ($header.Count -lt 2 -or $header[1] -notmatch '^Agent PID: ([0-9]+) \| started ([0-9]+)$') { return }
    $started = [long]$Matches[2]
    $process = Get-Process -Id ([int]$Matches[1]) -ErrorAction SilentlyContinue
    if (-not $process) { return }
    try {
        if (-not $process.HasExited -and $process.StartTime.ToUniversalTime().Ticks -eq $started) {
            $matching = $process
            $process = $null
            return $matching
        }
    } finally { if ($process) { $process.Dispose() } }
}

function Set-AgentStartupShortcut([string] $ShortcutPath, [bool] $Enabled, [string] $SdlPath, [string] $Profile) {
    if (-not $Enabled) {
        [IO.File]::Delete($ShortcutPath)
        return
    }

    $folder = [IO.Path]::GetDirectoryName($ShortcutPath)
    [void][IO.Directory]::CreateDirectory($folder)
    $temp = Join-Path $folder ([guid]::NewGuid().ToString() + '.lnk')
    $shell = $null
    $shortcut = $null
    try {
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut($temp)
        $shortcut.TargetPath = Get-AgentPowerShell
        $shortcut.Arguments = '-NoProfile -WindowStyle Hidden -File "{0}" -SignIn -SignInSdlPath "{1}" -SignInProfile "{2}"' -f
            (Join-Path $PSScriptRoot 'InicioAgente.ps1'), $SdlPath, $Profile
        $shortcut.WorkingDirectory = $PSScriptRoot
        $shortcut.Description = 'Start Desktop Controller when signing in'
        $shortcut.WindowStyle = 7
        $shortcut.Save()
        if ([IO.File]::Exists($ShortcutPath)) { [IO.File]::Replace($temp, $ShortcutPath, [NullString]::Value) }
        else { [IO.File]::Move($temp, $ShortcutPath) }
    } finally {
        if ($shortcut) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shortcut) }
        if ($shell) { [void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell) }
        [IO.File]::Delete($temp)
    }
}

if ($OpenConfigurator) {
    $process = Start-AgentConfigurator (Join-Path $PSScriptRoot 'Configurador.ps1') (Get-AgentPowerShell)
    $process.Dispose()
} elseif ($SignIn) {
    $ErrorActionPreference = 'Stop'
    $logs = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'DesktopController'
    $resident = $null
    try {
        if ([Threading.Mutex]::TryOpenExisting('Local\DesktopController.ResidentAgent', [ref]$resident)) { return }
        $process = Start-ManagedAgentProcess $SignInSdlPath $SignInProfile $logs
        $process.Dispose()
    } catch {
        [void][IO.Directory]::CreateDirectory($logs)
        [IO.File]::WriteAllText((Join-Path $logs 'agente-error.log'), $_.Exception.GetBaseException().Message)
    } finally {
        if ($resident) { $resident.Dispose() }
    }
}
