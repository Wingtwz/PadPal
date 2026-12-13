# Entry point for the service tray, launched with the console user's token.
$ErrorActionPreference = 'Stop'
Start-Process -FilePath (Join-Path $PSScriptRoot 'DesktopController.exe') -WorkingDirectory $PSScriptRoot
