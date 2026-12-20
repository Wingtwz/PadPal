#requires -Version 5.1
# Build the Windows application and both Rust binaries. Package.ps1 adds SDL.
param(
    [Alias('Destino')][string] $Destination = (Join-Path $PSScriptRoot '..\artifacts\build'),
    [switch] $Offline
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
$target = Join-Path $root 'target\release'
$project = Join-Path $root 'src\manager\DesktopController.csproj'
$dotnet = Join-Path $root '.tools\dotnet\dotnet.exe'
if (!(Test-Path -LiteralPath $dotnet -PathType Leaf)) {
    $dotnet = (Get-Command dotnet.exe -ErrorAction Stop).Source
}

$cargoOptions = @()
$dotnetOptions = @()
if ($Offline) {
    $cargoOptions += '--offline'
    # Restore only from the local NuGet cache and the SDK's installed reference packs.
    $dotnetOptions += "-p:RestoreSources=$root"
    $dotnetOptions += '-p:NuGetAudit=false'
}
cargo build --locked --release --bins --manifest-path (Join-Path $root 'Cargo.toml') --target-dir (Join-Path $root 'target') @cargoOptions
if ($LASTEXITCODE) { throw 'Failed to build the agent and service.' }
& $dotnet build $project -c Release -o $Destination @dotnetOptions
if ($LASTEXITCODE) { throw 'Failed to build the manager.' }
foreach ($name in 'desktop-controller-agent.exe','desktop-controller-service.exe') {
    Copy-Item -LiteralPath (Join-Path $target $name) -Destination $Destination
}
$version = (Get-Item -LiteralPath (Join-Path $Destination "DesktopController.dll")).VersionInfo.ProductVersion
$agentVersion = & (Join-Path $Destination "desktop-controller-agent.exe") --version
if ($LASTEXITCODE -or $agentVersion -cne $version) { throw "Version mismatch: $agentVersion / $version" }
Write-Output (Join-Path $Destination 'DesktopController.exe')
