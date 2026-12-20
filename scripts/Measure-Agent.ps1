[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Disconnected', 'Idle', 'Cursor')]
    [string] $Scenario,
    [ValidateRange(1, 3600)]
    [int] $Seconds = 30,
    [ValidateRange(1, 2147483647)]
    [int] $AgentProcessId,
    [string] $OutputPath,
    [string] $Notes = ''
)

$ErrorActionPreference = 'Stop'
if (-not $AgentProcessId) {
    $runtime = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'DesktopController'
    $log = Join-Path $runtime 'agente.log'
    $identity = Get-Content -LiteralPath $log -TotalCount 3 -ErrorAction SilentlyContinue |
        Select-String '^Agent PID: ([0-9]+) \| started ([0-9]+)$' | Select-Object -First 1
    if (-not $identity) { throw 'Start the agent from Desktop Controller, or specify -AgentProcessId.' }
    $AgentProcessId = [int]$identity.Matches[0].Groups[1].Value
    $expectedStart = [long]$identity.Matches[0].Groups[2].Value
}

$process = Get-Process -Id $AgentProcessId
try {
    $started = $process.StartTime.ToUniversalTime().Ticks
    if ($expectedStart -and $started -ne $expectedStart) { throw 'The agent in the log has already stopped.' }
    $workingSets = [Collections.Generic.List[double]]::new()
    $privateMemory = [Collections.Generic.List[double]]::new()
    $cpuStart = $process.TotalProcessorTime.TotalSeconds
    $begin = [DateTime]::UtcNow
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'The agent stopped during the measurement.' }
        $workingSets.Add($process.WorkingSet64 / 1MB)
        $privateMemory.Add($process.PrivateMemorySize64 / 1MB)
        if ($timer.Elapsed.TotalSeconds -ge $Seconds) { break }
        $wait = [Math]::Min(250, [Math]::Max(1, [int](($Seconds - $timer.Elapsed.TotalSeconds) * 1000)))
        Start-Sleep -Milliseconds $wait
    } while ($true)
    $elapsed = $timer.Elapsed.TotalSeconds
    $cores = [Environment]::ProcessorCount
    $cpu = ($process.TotalProcessorTime.TotalSeconds - $cpuStart) / $elapsed * 100
    $working = $workingSets | Measure-Object -Average -Maximum
    $private = $privateMemory | Measure-Object -Average -Maximum
    $result = [pscustomobject][ordered]@{
        StartedUtc = $begin.ToString('o')
        Computer = [Environment]::MachineName
        Windows = [Environment]::OSVersion.Version.ToString()
        LogicalProcessors = $cores
        AgentProcessId = $AgentProcessId
        Scenario = $Scenario
        DurationSeconds = [Math]::Round($elapsed, 2)
        CpuOneCorePercent = [Math]::Round($cpu, 3)
        CpuMachinePercent = [Math]::Round($cpu / $cores, 3)
        WorkingSetAverageMiB = [Math]::Round($working.Average, 2)
        WorkingSetPeakMiB = [Math]::Round($working.Maximum, 2)
        PrivateAverageMiB = [Math]::Round($private.Average, 2)
        PrivatePeakMiB = [Math]::Round($private.Maximum, 2)
        Samples = $working.Count
        Notes = $Notes
    }
    if ($OutputPath) {
        $options = @{ LiteralPath = $OutputPath; Append = $true; Encoding = 'UTF8' }
        if ($PSVersionTable.PSEdition -eq 'Desktop') { $options.NoTypeInformation = $true }
        $result | Export-Csv @options
    }
    $result
} finally { $process.Dispose() }
