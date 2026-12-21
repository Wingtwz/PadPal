#requires -Version 5.1
param(
    [string] $Cache = (Join-Path $PSScriptRoot '..\.tools'),
    [string] $Iscc,
    [Alias('SinRed')][switch] $Offline
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Cache = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Cache)).FullName
$stage = Join-Path $root ('target\package\' + [guid]::NewGuid().ToString('N'))
$output = [IO.Directory]::CreateDirectory((Join-Path $root 'artifacts\packages')).FullName
if (!$Iscc) {
    $Iscc = @((Join-Path $Cache 'Inno6\ISCC.exe'),
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    if (!$Iscc) { $Iscc = (Get-Command ISCC.exe -ErrorAction Stop).Source }
}

function Get-VerifiedDependency([string]$Url, [string]$Digest, [string]$Algorithm) {
    $file = Join-Path $Cache ([IO.Path]::GetFileName($Url))
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) {
        if ($Offline) { throw "Missing cached file $file" }
        $tmp = "$file.$([guid]::NewGuid()).part"
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $tmp
            if ((Get-FileHash -LiteralPath $tmp -Algorithm $Algorithm).Hash -ne $Digest) {
                throw "Download verification failed: $Url"
            }
            [IO.File]::Move($tmp, $file)
        } finally {
            if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp }
        }
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm $Algorithm).Hash -ne $Digest) {
        throw "Hash mismatch: $file"
    }
    return $file
}

$sdl = Get-Content -LiteralPath "$root\src\manager\SDL3.json" -Raw | ConvertFrom-Json
$v = $sdl.version
$zip = Get-VerifiedDependency "https://github.com/libsdl-org/SDL/releases/download/release-$v/SDL3-$v-win32-x64.zip" $sdl.archiveSha256 SHA256
$runtime = Get-VerifiedDependency 'https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/10.0.16/windowsdesktop-runtime-10.0.16-win-x64.exe' '1E4789B5CAE57483BF4F2F1E8FE7580E0FEC466FB440EEFD39230765B2EED77F32BCBE661CA3BC68450446FFB082798C3E628A0388F53096A738A464BF13D58D' SHA512

& "$PSScriptRoot\Build.ps1" -Destination $stage -Offline:$Offline
# Convert the repository changelog to plain text for Setup's scrollable Ready memo.
$history = Get-Content -LiteralPath "$root\CHANGELOG.md" -Encoding UTF8 |
    Where-Object { $_ -notmatch '^# ' -and $_ -notmatch '^\[[^\]]+\]:' } |
    ForEach-Object {
        $_ -replace '^## \[([^\]]+)\]', '$1' -replace '^### (.+)$', '$1:' -replace '\*\*|`', '' -replace '^- ', "$([char]0x2022) "
    }
# A release leaves an empty Unreleased section above the latest version.
$text = ($history -join "`r`n").Trim() -replace '(?m)^Unreleased\s+(?=\d+\.\d+\.\d+ - )', ''
[IO.File]::WriteAllText("$stage\Changelog.txt", $text, [Text.UTF8Encoding]::new($true))

Add-Type -AssemblyName System.IO.Compression.FileSystem
$folder = [IO.Directory]::CreateDirectory("$stage\SDL").FullName
$licenses = [IO.Directory]::CreateDirectory("$stage\Licenses").FullName
Copy-Item -LiteralPath "$root\LICENSE" -Destination "$licenses\PadPal.txt"
Copy-Item -LiteralPath "$root\src\manager\Fonts\OFL.txt" -Destination "$licenses\Geom.txt"
& "$PSScriptRoot\ThirdPartyNotices.ps1" -Destination "$licenses\THIRD-PARTY-NOTICES.txt"
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    foreach ($name in 'SDL3.dll','LICENSE.txt') {
        $entry = $archive.GetEntry($name)
        if (!$entry -or !$entry.Length) { throw "Missing $name in $zip" }
        $destination = if ($name -eq "LICENSE.txt") { "$licenses\SDL3.txt" } else { "$folder\$name" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $destination)
    }
} finally { $archive.Dispose() }
$dll = "$folder\SDL3.dll"
if ((Get-FileHash -LiteralPath $dll).Hash -ne $sdl.dllSha256) { throw 'SDL3.dll does not match the manifest.' }
$probe = & "$stage\PadPal-Agent.exe" --check-sdl $dll
if ($LASTEXITCODE -ne 0 -or !("$probe".StartsWith("SDL $v | "))) { throw "Incompatible SDL: $probe" }
Write-Output $probe
$metadata = (Get-Item -LiteralPath "$stage\PadPal.dll").VersionInfo
$releaseVersion = $metadata.ProductVersion
$productName = $metadata.ProductName
if ($productName -cnotmatch '^[A-Za-z][A-Za-z0-9]*$') { throw 'Invalid product name.' }
if (!$releaseVersion) { throw 'Missing manager version.' }
& $Iscc /Q "/DProductName=$productName" "/DReleaseVersion=$releaseVersion" "/DPayload=$stage" "/DDesktopRuntime=$runtime" "/O$output" "$root\installer\PadPal.iss"
if ($LASTEXITCODE) { throw 'Failed to compile the installer.' }
Get-FileHash -LiteralPath "$output\$productName-$releaseVersion-x64.exe" | Format-List Path,Hash
