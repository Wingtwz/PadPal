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
$project = Join-Path $root 'src\manager\PadPal.csproj'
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
# Keep local checkout and toolchain paths out of distributed Rust binaries.
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $flags = @()
    if ($previousFlags) { $flags += $previousFlags }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split "\s+" }
    $flags += "--remap-path-prefix=$root=/PadPal"
    if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$env:CARGO_HOME=/cargo" }
    if ($env:RUSTUP_HOME) { $flags += "--remap-path-prefix=$env:RUSTUP_HOME=/rustup" }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --locked --release --bins --manifest-path (Join-Path $root 'Cargo.toml') --target-dir (Join-Path $root 'target') @cargoOptions
} finally { $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags }
if ($LASTEXITCODE) { throw 'Failed to build the agent and service.' }
& $dotnet build $project -c Release "-p:PathMap=$root=/PadPal" -p:EnableSourceLink=false -o $Destination @dotnetOptions
if ($LASTEXITCODE) { throw 'Failed to build the manager.' }
foreach ($name in 'PadPal-Agent.exe','PadPal-Service.exe') {
    Copy-Item -LiteralPath (Join-Path $target $name) -Destination $Destination
}
$version = (Get-Item -LiteralPath (Join-Path $Destination "PadPal.dll")).VersionInfo.ProductVersion
$agentVersion = & (Join-Path $Destination "PadPal-Agent.exe") --version
if ($LASTEXITCODE -or $agentVersion -cne $version) { throw "Version mismatch: $agentVersion / $version" }
Write-Output (Join-Path $Destination 'PadPal.exe')
