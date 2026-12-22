#requires -Version 5.1
<#
.SYNOPSIS
Prepare and test locally, publish the same installer, or start development.
.EXAMPLE
.\scripts\Release.ps1 -Prepare -Version 0.2.2 -Offline
.EXAMPLE
.\scripts\Release.ps1 -Publish -Version 0.2.2 -WhatIf
.EXAMPLE
.\scripts\Release.ps1 -StartDevelopment -Version 0.2.3
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory, ParameterSetName='Prepare')][switch] $Prepare,
    [Parameter(Mandatory, ParameterSetName='Publish')][switch] $Publish,
    [Parameter(Mandatory, ParameterSetName='Development')][switch] $StartDevelopment,
    [Parameter(ParameterSetName='Prepare')][switch] $Offline,
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$')]
    [string] $Version
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$repo = 'Wingtwz/PadPal'
$tag = "v$Version"
$files = 'Cargo.toml','Cargo.lock','CHANGELOG.md'
$installer = "PadPal-$Version-x64.exe"
$exe = "$root\artifacts\packages\$installer"
$manifest = "$exe.json"
$utf8 = [Text.UTF8Encoding]::new($false)

function Invoke-Checked {
    param($Command)
    $Arguments = $args
    & $Command @Arguments
    if ($LASTEXITCODE) { throw "$Command $Arguments failed ($LASTEXITCODE)." }
}

function Assert-Changes([string[]] $Allowed) {
    foreach ($line in (Invoke-Checked git --no-optional-locks status --porcelain=v1 -uall)) {
        if (!$line.StartsWith(' M ') -or $line.Substring(3) -notin $Allowed) {
            throw "Unexpected change. Resolve it before continuing: $line"
        }
    }
}

function Get-Fingerprint {
    foreach ($file in $files) { (Get-FileHash -LiteralPath $file).Hash }
}

function Set-PackageVersion($Target) {
    $pattern = [regex]'(?m)(^name = "PadPal"\r?\nversion = ")([^"]+)(")'
    $updates = @{}
    foreach ($file in $files[0,1]) {
        $text = [IO.File]::ReadAllText("$root\$file")
        if ($pattern.Matches($text).Count -ne 1 -or $pattern.Match($text).Groups[2].Value -cne $current) {
            throw "Unexpected PadPal version in $file."
        }
        $offset = $pattern.Match($text).Groups[2].Index
        $updates[$file] = $text.Remove($offset, $current.Length).Insert($offset, $Target)
    }
    foreach ($file in $updates.Keys) { [IO.File]::WriteAllText("$root\$file", $updates[$file], $utf8) }
}

Push-Location $root
try {
    if ((Invoke-Checked git branch --show-current) -cne 'main') { throw 'Switch to main first.' }
    $head = Invoke-Checked git rev-parse HEAD
    $current = ([regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), 'name = "PadPal"\r?\nversion = "([^"]+)"')).Groups[1].Value
    if ($StartDevelopment) {
        Assert-Changes @()
        if ($current -like '*-dev' -or [version]$Version -le [version]$current -or
            (Invoke-Checked git rev-parse "v$current^{commit}") -ne $head) {
            throw 'Start development from the tagged release with a higher version.'
        }
        if ($PSCmdlet.ShouldProcess('main', "Update Cargo.toml and Cargo.lock and commit $Version-dev locally")) {
            Set-PackageVersion "$Version-dev"
            Invoke-Checked git commit -m "chore: start PadPal $Version-dev" -- Cargo.toml Cargo.lock
        }
        return
    }

    Assert-Changes $files
    $original = [IO.File]::ReadAllText("$root\CHANGELOG.md")
    $newline = if ($original.Contains("`r`n")) { "`r`n" } else { "`n" }
    $log = $original.Replace("`r","")
    $sections = [regex]::Matches($log,'(?m)^## \[([^\]]+)\](?: - \d{4}-\d{2}-\d{2})?$')
    if ($sections.Count -lt 2 -or $sections[0].Value -cne '## [Unreleased]') { throw 'Invalid changelog headings.' }
    $ready = $sections[1].Groups[1].Value -eq $Version
    $index = [int]$ready
    if ($sections.Count -le ($index+1)) { throw 'Missing previous release.' }
    $previous = $sections[$index+1].Groups[1].Value
    $priorTag = "v$previous"
    if ([version]$Version -le [version]$previous -or
        (Invoke-Checked git describe --tags --match 'v[0-9]*' --abbrev=0 HEAD) -cne $priorTag) {
        throw 'Check the previous release tag and requested version.'
    }
    if (Invoke-Checked git tag --list $tag) { throw "$tag already exists." }
    $start = $sections[$index].Index + $sections[$index].Length
    $notes = $log.Substring($start, $sections[$index+1].Index - $start).Trim()
    if ($notes -notmatch '(?m)^- \S') { throw 'No release notes to publish.' }
    $compare = "https://github.com/$repo/compare"
    $old = "[Unreleased]: $compare/$priorTag...HEAD"
    $links = "[Unreleased]: $compare/$tag...HEAD`n[$Version]: $compare/$priorTag...$tag"
    if (!$ready) {
        if (!$Prepare -or $current -cne "$Version-dev" -or ($log.Split("`n") -cnotcontains $old) -or
            $log.Contains("[$Version]:") -or $log.Contains("## [$Version]")) { throw 'Check version and changelog references.' }
        $log = $log.Replace('## [Unreleased]', "## [Unreleased]`n`n## [$Version] - $(Get-Date -Format yyyy-MM-dd)").Replace($old,$links)
    } elseif ($current -cne $Version -or !$log.Contains($links) -or
        !$log.Contains("## [Unreleased]`n`n## [$Version] - ")) { throw 'Invalid prepared version or changelog.' }

    # Only the version may differ from the committed Cargo files.
    foreach ($file in $files[0,1]) {
        $baseText = (Invoke-Checked git show "HEAD:$file") -join "`n"
        $expected = $baseText.Replace("name = `"PadPal`"`nversion = `"$Version-dev`"", "name = `"PadPal`"`nversion = `"$current`"")
        if ($expected -cne ((Get-Content -LiteralPath $file -Encoding UTF8) -join "`n")) {
            throw "Unexpected changes in $file."
        }
    }

    if ($Prepare) {
        if (!$PSCmdlet.ShouldProcess($tag, "Update Cargo files, changelog and links, run cargo test --locked and package $installer")) { return }
        Set-PackageVersion $Version
        [IO.File]::WriteAllText("$root\CHANGELOG.md", $log.Replace("`n",$newline), $utf8)
        if (Test-Path -LiteralPath $manifest) { Remove-Item -LiteralPath $manifest }
        $before = Get-Fingerprint
        $options = @('test','--locked')
        if ($Offline) { $options += '--offline' }
        Invoke-Checked cargo @options
        & "$PSScriptRoot\Package.ps1" -Offline:$Offline
        Assert-Changes $files
        if ((Invoke-Checked git rev-parse HEAD) -ne $head -or (Compare-Object $before (Get-Fingerprint) -SyncWindow 0)) {
            throw 'Source changed during preparation.'
        }
        $record = @{ base=$head; inputs=$before; hash=(Get-FileHash $exe).Hash }
        [IO.File]::WriteAllText($manifest, ($record | ConvertTo-Json), $utf8)
        return
    }

    $record = Get-Content -Raw -LiteralPath $manifest | ConvertFrom-Json
    if ($record.base -ne $head -or $record.hash -ne (Get-FileHash $exe).Hash -or
        (Compare-Object $record.inputs (Get-Fingerprint) -SyncWindow 0)) { throw 'Inputs or installer changed. Prepare again.' }
    if ((Invoke-Checked git remote get-url origin) -cne (Invoke-Checked git remote get-url --push origin)) {
        throw 'Fetch and push URLs differ.'
    }
    $origin = Invoke-Checked git remote get-url --push origin
    if ($origin -notin "https://github.com/$repo.git","https://github.com/$repo","git@github.com:$repo.git") {
        throw 'Unexpected origin. Check the GitHub repository.'
    }
    $remote = Invoke-Checked git ls-remote origin refs/heads/main "refs/tags/$tag"
    if (@($remote).Count -ne 1 -or $remote -cne "$head`trefs/heads/main") {
        throw 'Remote main differs or the tag already exists.'
    }
    $existing = Invoke-Checked gh release list --repo $repo --limit 100 --json tagName --jq '.[].tagName'
    if ($existing -contains $tag) { throw 'Release already exists.' }
    if (!$PSCmdlet.ShouldProcess($repo, "Commit, tag $tag, push main and tag, publish $installer as latest and verify SHA-256")) { return }

    Invoke-Checked git commit -m "release: prepare PadPal $Version" -- @files
    $commit = Invoke-Checked git rev-parse HEAD
    Assert-Changes @()
    Invoke-Checked git tag -a $tag -m "PadPal $tag" $commit
    Invoke-Checked git push --atomic origin "refs/heads/main:refs/heads/main" "refs/tags/$tag"
    $published = Invoke-Checked git ls-remote origin "refs/tags/$tag^{}"
    if ($published -cne "$commit`trefs/tags/$tag^{}") { throw 'Unexpected remote tag.' }
    $notesPath = "$exe.notes.md"
    [IO.File]::WriteAllText($notesPath, $notes, $utf8)
    Invoke-Checked gh release create $tag $exe --repo $repo --verify-tag --title "PadPal $tag" --notes-file $notesPath --latest
    $release = (Invoke-Checked gh api "repos/$repo/releases/latest") | ConvertFrom-Json
    $asset = @($release.assets | Where-Object name -CEQ $installer)
    if ($release.tag_name -cne $tag -or $release.name -cne "PadPal $tag" -or
        $release.body.Replace("`r","").Trim() -cne $notes -or $asset.Count -ne 1 -or
        $asset[0].digest -ne "sha256:$($record.hash)") { throw 'Check the published release and asset digest on GitHub.' }
    Write-Output $commit $release.html_url $asset[0].browser_download_url $asset[0].digest
} finally {
    Pop-Location
}
