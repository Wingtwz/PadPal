param(
    [string] $Configurator,
    [string] $PowerShellPath,
    [string] $SdlPath,
    [string] $ProfilePath,
    [string] $StopEventName,
    [Threading.WaitHandle] $Shutdown,
    [hashtable] $Strings
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
. (Join-Path $PSScriptRoot 'InicioAgente.ps1')
$tray = [Windows.Forms.NotifyIcon]::new()
$menu = [Windows.Forms.ContextMenuStrip]::new()
$timer = [Windows.Forms.Timer]::new()
$context = [Windows.Forms.ApplicationContext]::new()

try {
    $tray.Text = $Strings.Title
    $tray.Icon = [Drawing.SystemIcons]::Application
    $tray.ContextMenuStrip = $menu

    $open = {
        try {
            $process = Start-AgentConfigurator $Configurator $PowerShellPath $SdlPath $ProfilePath
            try { [Console]::WriteLine("Notification area: configurator launched (PID {0}).", $process.Id) }
            finally { $process.Dispose() }
        } catch {
            $message = $_.Exception.GetBaseException().Message
            [Console]::Error.WriteLine("Notification area: " + $message)
            $tray.BalloonTipTitle = $Strings.Title
            $tray.BalloonTipText = $message
            $tray.ShowBalloonTip(3000)
        }
    }
    $openItem = $menu.Items.Add($Strings.OpenConfigurator)
    $openItem.Add_Click($open)
    $tray.Add_DoubleClick($open)
    $stopItem = $menu.Items.Add($Strings.Stop)
    $stopItem.Add_Click({
        $stop = $null
        if ([Threading.EventWaitHandle]::TryOpenExisting($StopEventName, [ref]$stop)) {
            try { [void]$stop.Set() } finally { $stop.Dispose() }
        }
    })

    $timer.Interval = 250
    $timer.Add_Tick({
        if ($Shutdown.WaitOne(0)) {
            $context.ExitThread()
        } elseif (-not $tray.Visible) {
            $stop = $null
            if ([Threading.EventWaitHandle]::TryOpenExisting($StopEventName, [ref]$stop)) {
                $stop.Dispose()
                $tray.Visible = $true
            }
        }
    })
    $timer.Start()
    [Windows.Forms.Application]::Run($context)
} finally {
    $tray.Visible = $false
    $timer.Dispose()
    $menu.Dispose()
    $tray.Dispose()
    $context.Dispose()
}
