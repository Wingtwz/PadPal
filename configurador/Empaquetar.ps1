#requires -Version 5.1
param(
    [string] $Cache = (Join-Path $PSScriptRoot '..\.tools'),
    [string] $Iscc,
    [switch] $SinRed,
    [switch] $Dev
)
$ErrorActionPreference = 'Stop'
$Cache = [IO.Directory]::CreateDirectory($Cache).FullName
$stage = Join-Path $PSScriptRoot ('obj\Alpha\' + [guid]::NewGuid().ToString('N'))
$output = Join-Path $PSScriptRoot 'bin\Alpha'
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
        if ($SinRed) { throw "Falta el archivo local $file" }
        $tmp = "$file.$([guid]::NewGuid()).part"
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $tmp
            if ((Get-FileHash -LiteralPath $tmp -Algorithm $Algorithm).Hash -ne $Digest) {
                throw "Descarga no verificada: $Url"
            }
            [IO.File]::Move($tmp, $file)
        } finally {
            if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp }
        }
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm $Algorithm).Hash -ne $Digest) {
        throw "Hash incorrecto: $file"
    }
    return $file
}

$sdl = Get-Content -LiteralPath "$PSScriptRoot\SDL3.json" -Raw | ConvertFrom-Json
$v = $sdl.version
$zip = Get-VerifiedDependency "https://github.com/libsdl-org/SDL/releases/download/release-$v/SDL3-$v-win32-x64.zip" $sdl.archiveSha256 SHA256
$runtime = Get-VerifiedDependency 'https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/10.0.16/windowsdesktop-runtime-10.0.16-win-x64.exe' '1E4789B5CAE57483BF4F2F1E8FE7580E0FEC466FB440EEFD39230765B2EED77F32BCBE661CA3BC68450446FFB082798C3E628A0388F53096A738A464BF13D58D' SHA512

& "$PSScriptRoot\Publicar.ps1" -Destino $stage -Dev:$Dev
Add-Type -AssemblyName System.IO.Compression.FileSystem
$folder = [IO.Directory]::CreateDirectory("$stage\SDL").FullName
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    foreach ($name in 'SDL3.dll','LICENSE.txt') {
        $entry = $archive.GetEntry($name)
        if (!$entry -or !$entry.Length) { throw "Falta $name en $zip" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$folder\$name")
    }
} finally { $archive.Dispose() }
$dll = "$folder\SDL3.dll"
if ((Get-FileHash -LiteralPath $dll).Hash -ne $sdl.dllSha256) { throw 'SDL3.dll no coincide con el manifiesto.' }
$probe = & "$stage\desktop-controller-agent.exe" --check-sdl $dll
if ($LASTEXITCODE -ne 0 -or !("$probe".StartsWith("SDL $v | "))) { throw "SDL incompatible: $probe" }
Write-Output $probe
$releaseVersion = (Get-Item -LiteralPath "$stage\DesktopController.dll").VersionInfo.ProductVersion
if (!$releaseVersion) { throw 'Falta la versión del configurador.' }
& $Iscc /Q "/DReleaseVersion=$releaseVersion" "/DPayload=$stage" "/DDesktopRuntime=$runtime" "/O$output" "$PSScriptRoot\Alpha.iss"
if ($LASTEXITCODE) { throw 'Error al compilar el instalador.' }
Get-FileHash -LiteralPath "$output\DesktopController-$releaseVersion-x64.exe" | Format-List Path,Hash
