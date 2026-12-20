#requires -Version 5.1
# Collect notices from the same locked packages and toolchain used by Build.ps1.
param([Parameter(Mandatory)][string]$Destination)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$rust = rustc -vV
if ($LASTEXITCODE) { throw 'Cannot identify rustc.' }
$hostTriple = ($rust | Where-Object { $_ -like 'host: *' }) -replace '^host: ', ''
$sysroot = rustc --print sysroot
if ($LASTEXITCODE) { throw 'Cannot locate Rust notices.' }
$docs = Join-Path $sysroot 'share\doc\rust'
$metadata = cargo metadata --manifest-path "$root\Cargo.toml" --locked --offline --format-version 1 --filter-platform $hostTriple
if ($LASTEXITCODE) { throw 'Cannot resolve the locked dependency graph.' }
$graph = $metadata | ConvertFrom-Json

function Read-CrateLicense($Package, [string]$Name) {
    $dir = [IO.Path]::GetDirectoryName($Package.manifest_path)
    $path = Join-Path $dir $Name
    if ([IO.File]::Exists($path)) { return [IO.File]::ReadAllText($path) }

    # Cargo can omit license files from the unpacked source tree.
    $archive = ($dir -replace '\\registry\\src\\', '\registry\cache\') + '.crate'
    $entry = "$($Package.name)-$($Package.version)/$Name"
    $text = tar.exe -xOf $archive $entry
    if ($LASTEXITCODE -or !$text) { throw "Missing $entry in $archive" }
    return $text -join [Environment]::NewLine
}

$notices = [Text.StringBuilder]::new()
[void]$notices.AppendLine('PadPal third-party notices').AppendLine()
$previousEncoding = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($pkg in ($graph.packages | Sort-Object name, version)) {
        if ($pkg.id -eq $graph.resolve.root) { continue }
        $licenses = switch -Exact ($pkg.license) {
            'MIT' { 'LICENSE-MIT' }
            'MIT OR Apache-2.0' { 'LICENSE-MIT' }
            'Unlicense OR MIT' { 'LICENSE-MIT' }
            '(MIT OR Apache-2.0) AND Unicode-3.0' { 'LICENSE-MIT'; 'LICENSE-UNICODE' }
            default { throw "Review license for $($pkg.name): $($pkg.license)" }
        }
        [void]$notices.AppendLine("$($pkg.name) $($pkg.version) - $($pkg.license)")
        foreach ($name in $licenses) {
            if ($pkg.name -like 'windows*') { $name = $name.ToLowerInvariant() }
            $text = Read-CrateLicense $pkg $name
            if (!$text.Trim() -or $text.Contains([char]0xfffd)) { throw "Invalid notice for $($pkg.name)" }
            [void]$notices.AppendLine($text.Trim()).AppendLine()
        }
    }
} finally { [Console]::OutputEncoding = $previousEncoding }

# Preserve the toolchain's third-party attribution text, including escaped characters.
$html = [IO.File]::ReadAllText("$docs\COPYRIGHT-library.html")
if ($html -notmatch 'Rust Standard Library' -or $html -notmatch '</html>') { throw 'Invalid Rust library notices.' }
[void]$notices.AppendLine($rust[0]).AppendLine([Net.WebUtility]::HtmlDecode(($html -replace '<[^>]+>', '')))
foreach ($file in (Get-ChildItem -LiteralPath "$docs\licenses" -Filter '*.txt' | Sort-Object Name)) {
    [void]$notices.AppendLine($file.Name).AppendLine([IO.File]::ReadAllText($file.FullName))
}
[IO.File]::WriteAllText($Destination, $notices.ToString(), [Text.UTF8Encoding]::new($false))
