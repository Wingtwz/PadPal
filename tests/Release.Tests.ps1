# Run with pwsh -File tests/Release.Tests.ps1. No GitHub access or real builds.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$temp = Join-Path ([IO.Path]::GetTempPath()) "padpal-release-$([guid]::NewGuid())"
$remote = "$temp/origin.git"
function Assert-True($Condition, $Message) { if (!$Condition) { throw $Message } }
function Assert-Failure([scriptblock] $Action, $Pattern) {
    try { & $Action } catch { if ($_ -match $Pattern) { return }; throw }
    throw "Expected failure: $Pattern"
}
function cargo {
    Assert-True ("$args" -eq 'test --locked --offline') 'Missing offline test options'
    $global:LASTEXITCODE = 0
}
$mock = @{}
function gh {
    $global:LASTEXITCODE = 0
    switch ($args[0]) {
        release {
            if ($args[1] -eq 'list') { return }
            Assert-True ($args[1] -eq 'create' -and $args[2] -eq 'v1.0.1') 'Wrong tag'
            $mock.body = [IO.File]::ReadAllText($args[($args.IndexOf('--notes-file') + 1)])
            $mock.digest = (Get-FileHash $args[3]).Hash
        }
        api {
            @{ tag_name='v1.0.1'; name='PadPal v1.0.1'; body=$mock.body
               assets=@(@{name='PadPal-1.0.1-x64.exe'; digest="sha256:$($mock.digest)"}) } | ConvertTo-Json -Depth 4
        }
        default { throw "Unexpected gh command $args" }
    }
}
New-Item -ItemType Directory "$temp/work/scripts" | Out-Null
Push-Location "$temp/work"
try {
    git init -q -b main
    git init -q --bare $remote
    git config core.autocrlf false
    git config user.name Test
    git config user.email test@example.invalid
    git config commit.gpgsign false
    git config tag.gpgsign false
    git config core.hooksPath .no-hooks
    git remote add origin $remote
    # Keep all transport local while simulating the production URL check.
    function git {
        if ("$args" -in 'remote get-url --push origin','remote get-url origin') {
            $global:LASTEXITCODE = 0
            return 'https://github.com/Wingtwz/PadPal.git'
        }
        & git.exe @args
    }
    Copy-Item "$root/scripts/Release.ps1" scripts
    '/artifacts/' | Set-Content .gitignore
    @"
param([switch] `$Offline)
if (!`$Offline) { throw 'Missing offline packaging flag' }
[IO.Directory]::CreateDirectory("`$PWD/artifacts/packages") | Out-Null
'installer' | Set-Content artifacts/packages/PadPal-1.0.1-x64.exe
"@ | Set-Content scripts/Package.ps1
    @"
## [Unreleased]

### Added

- New feature.

## [1.0.0] - 2026-01-01

- Earlier feature.

[Unreleased]: https://github.com/Wingtwz/PadPal/compare/v1.0.0...HEAD
"@ | Set-Content CHANGELOG.md
    'name = "PadPal"','version = "1.0.1-dev"' | Set-Content Cargo.toml
    Copy-Item Cargo.toml Cargo.lock
    git add .
    git commit -qm fixture
    git tag v1.0.0
    git push -q origin main
    $run = './scripts/Release.ps1'
    $exe = 'artifacts/packages/PadPal-1.0.1-x64.exe'
    & $run -Prepare -Version 1.0.1 -WhatIf
    Assert-True (!(git status --porcelain) -and !(Test-Path artifacts)) 'Preview changed files'
    & $run -Prepare -Version 1.0.1 -Offline
    $log = Get-Content CHANGELOG.md -Raw
    Assert-True ($log.Contains('v1.0.0...v1.0.1') -and $log.Contains('v1.0.1...HEAD')) 'Missing links'
    & $run -Publish -Version 1.0.1 -WhatIf
    Assert-True (!(git tag -l v1.0.1)) 'Preview created tag'
    'tampered' | Set-Content $exe
    Assert-Failure { & $run -Publish -Version 1.0.1 } 'Inputs or installer changed'
    & $run -Prepare -Version 1.0.1 -Offline
    Add-Content CHANGELOG.md 'changed'
    Assert-Failure { & $run -Publish -Version 1.0.1 } 'Inputs or installer changed'
    [IO.File]::WriteAllText("$PWD/CHANGELOG.md", $log)
    & $run -Publish -Version 1.0.1
    Assert-True ($mock.body.Trim() -match '(?s)^### Added\s+- New feature\.$') 'Incorrect release notes'
    Assert-True ((git rev-parse HEAD) -eq (git rev-parse origin/main)) 'Push failed'
    & $run -StartDevelopment -Version 1.0.2 -WhatIf
    & $run -StartDevelopment -Version 1.0.2
    Assert-True ((git rev-parse HEAD~1) -eq (git rev-parse origin/main)) 'Development commit must be local'
    Assert-True ((Get-Content Cargo.lock -Raw).Contains('1.0.2-dev') -and !(git status --porcelain)) 'Wrong development state'
    'Release checks passed.'
} finally {
    Pop-Location
    if ((Resolve-Path $temp).Path -eq [IO.Path]::GetFullPath($temp) -and (Split-Path $temp -Leaf) -match '^padpal-release-[0-9a-f-]{36}$') {
        Remove-Item -LiteralPath $temp -Force -Recurse
    }
}
