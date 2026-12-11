if (-not ('DesktopController.Agent.ControllerDiagnostic' -as [type])) {
    $source = Get-Content (Join-Path $PSScriptRoot '../prototype/ControllerDiagnostic.cs') -Raw -Encoding UTF8
    $source = $source.Replace('public static partial class ControllerDiagnostic',
        "namespace DesktopController.Agent {`npublic static partial class ControllerDiagnostic")
    $agent = Get-Content (Join-Path $PSScriptRoot 'ResidentAgent.cs') -Raw -Encoding UTF8
    $capture = Get-Content (Join-Path $PSScriptRoot 'ControlCapture.cs') -Raw -Encoding UTF8
    $references = @{}
    if ($PSVersionTable.PSEdition -eq 'Desktop') {
        $references.ReferencedAssemblies = @('System.dll', 'System.Core.dll', 'System.Xml.dll')
    }
    Add-Type -TypeDefinition "$source`n$agent`n$capture`n}" @references
}

