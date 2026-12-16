# Reúne WPF y los dos binarios Rust. Empaquetar.ps1 incorpora SDL al instalador.
param([string]$Destino = (Join-Path $PSScriptRoot 'bin\Release\WPF'), [switch]$Dev)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = Join-Path $root 'agent-rust\target\apply'
$features = @()
if ($Dev) { $features = @("--features", "dev") }
cargo build --locked --release @features --manifest-path (Join-Path $root 'agent-rust\Cargo.toml') --target-dir $target
if ($LASTEXITCODE) { throw 'No se pudieron compilar el agente y el servicio.' }
dotnet build (Join-Path $PSScriptRoot 'DesktopController.csproj') -c Release "-p:Dev=$($Dev.IsPresent)" -o $Destino
if ($LASTEXITCODE) { throw 'No se pudo compilar el configurador.' }
foreach ($name in 'desktop-controller-agent.exe','desktop-controller-service.exe') {
    Copy-Item -LiteralPath (Join-Path "$target\release" $name) -Destination $Destino
}
$version = (Get-Item -LiteralPath (Join-Path $Destino "DesktopController.dll")).VersionInfo.ProductVersion
$agentVersion = & (Join-Path $Destino "desktop-controller-agent.exe") --version
if ($LASTEXITCODE -or $agentVersion -cne $version) { throw "Versiones incompatibles: $agentVersion / $version" }
Write-Output (Join-Path $Destino 'DesktopController.exe')
