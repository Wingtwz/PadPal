[CmdletBinding()]
param(
    [string] $Profile,
    [string] $SdlPath,
    [string] $Language = 'en'
)

$ErrorActionPreference = 'Stop'
$stringsPath = Join-Path $PSScriptRoot 'lang'
$ui = Import-PowerShellDataFile -LiteralPath (Join-Path $stringsPath 'en.psd1')
if ($Language -ne 'en') {
    $culture = [Globalization.CultureInfo]::GetCultureInfo($Language)
    $languageFile = Join-Path $stringsPath ($culture.Name + '.psd1')
    if (-not [IO.File]::Exists($languageFile)) {
        $languageFile = Join-Path $stringsPath ($culture.TwoLetterISOLanguageName + '.psd1')
    }
    if ([IO.File]::Exists($languageFile)) {
        foreach ($entry in (Import-PowerShellDataFile -LiteralPath $languageFile).GetEnumerator()) {
            $ui[$entry.Key] = $entry.Value
        }
    }
}
if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'STA') {
    throw $ui.Sta
}
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
. (Join-Path $PSScriptRoot 'Compilar.ps1')
. (Join-Path $PSScriptRoot 'InicioAgente.ps1')
[Windows.Forms.Application]::EnableVisualStyles()

$state = @{
    Path = $null
    Capture = $null
    CaptureTarget = $null
    UpdatingEditor = $false
    Deadline = [datetime]::MinValue
    Process = $null
    Modified = $false
}
$captureLock = [Threading.Mutex]::new($false, [DesktopController.Agent.ControllerDiagnostic]::CaptureName)
$runtime = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'DesktopController'
$baseProfile = Join-Path $PSScriptRoot 'Base.xml'
$agentLog = Join-Path $runtime 'agente.log'
$agentError = Join-Path $runtime 'agente-error.log'
$sdlPreference = Join-Path $runtime 'SDL3-path.txt'
if (-not $SdlPath -and [IO.File]::Exists($sdlPreference)) { $SdlPath = [IO.File]::ReadAllText($sdlPreference) }
$startupShortcut = Join-Path ([Environment]::GetFolderPath('Startup', 'DoNotVerify')) 'Desktop Controller.lnk'

$form = [Windows.Forms.Form]::new()
$form.Text = $ui.Title
$form.ClientSize = [Drawing.Size]::new(980, 590)
$form.MinimumSize = [Drawing.Size]::new(830, 460)
$form.StartPosition = 'CenterScreen'
$form.Font = [Drawing.Font]::new('Segoe UI', 10)
function New-Layout($Parent, [int[]] $Heights) {
    $panel = [Windows.Forms.TableLayoutPanel]::new()
    $panel.Dock = 'Fill'
    $panel.Padding = [Windows.Forms.Padding]::new(12)
    $panel.ColumnCount = 1
    $panel.RowCount = $Heights.Length
    foreach ($height in $Heights) {
        if ($height -eq 0) { [void]$panel.RowStyles.Add([Windows.Forms.RowStyle]::new('Percent', 100)) }
        else { [void]$panel.RowStyles.Add([Windows.Forms.RowStyle]::new('Absolute', $height)) }
    }
    $Parent.Controls.Add($panel)
    return $panel
}

function Add-Bar($Parent, [int] $Row) {
    $bar = [Windows.Forms.FlowLayoutPanel]::new()
    $bar.Dock = 'Fill'
    $bar.WrapContents = $false
    $Parent.Controls.Add($bar, 0, $Row)
    return $bar
}

function Add-Label($Parent, [string] $Text) {
    $label = [Windows.Forms.Label]::new()
    $label.Text = $Text
    $label.AutoSize = $true
    $label.Margin = [Windows.Forms.Padding]::new(3, 7, 9, 0)
    $Parent.Controls.Add($label)
    return $label
}

function Add-Button($Bar, [string] $Text, [scriptblock] $Action) {
    $button = [Windows.Forms.Button]::new()
    $button.Text = $Text
    $button.AutoSize = $true
    $button.Add_Click($Action)
    $Bar.Controls.Add($button)
}

function Add-TextBox($Bar, [int] $Width, [string] $Text) {
    $field = [Windows.Forms.TextBox]::new()
    $field.Width = $Width
    $field.Text = $Text
    $Bar.Controls.Add($field)
    return $field
}

function Add-CheckBox($Bar, [string] $Text) {
    $check = [Windows.Forms.CheckBox]::new()
    $check.Text = $Text
    $check.AutoSize = $true
    $check.Margin = [Windows.Forms.Padding]::new(10, 6, 3, 0)
    $Bar.Controls.Add($check)
    return $check
}

function Add-Choice($Bar, [string] $Label, [int] $Width, [string[]] $Options) {
    [void](Add-Label $Bar $Label)
    $choice = [Windows.Forms.ComboBox]::new()
    $choice.AccessibleName = $Label
    $choice.DropDownStyle = 'DropDownList'
    $choice.Width = $Width
    foreach ($option in $Options) { [void]$choice.Items.Add($option) }
    $Bar.Controls.Add($choice)
    return $choice
}

function Show-Failure($Problem) {
    $status.Text = $Problem.Exception.GetBaseException().Message
    [void][Windows.Forms.MessageBox]::Show($form, $status.Text, $ui.Title, 'OK', 'Error')
}

$layout = New-Layout $form @(38, 42, 0, 68)
$profileBar = Add-Bar $layout 0
$agentBar = Add-Bar $layout 1
$tabs = [Windows.Forms.TabControl]::new()
$tabs.Dock = 'Fill'
$layout.Controls.Add($tabs, 0, 2)
$generalPage = [Windows.Forms.TabPage]::new($ui.General)
$desktopPage = [Windows.Forms.TabPage]::new($ui.Desktop)
$shiftPage = [Windows.Forms.TabPage]::new($ui.Shift)
$tabs.TabPages.AddRange([Windows.Forms.TabPage[]]@($generalPage, $desktopPage, $shiftPage))
$tabs.SelectedTab = $desktopPage

$generalRows = @(40, 40, 40, 38, 42, 42, 42, 40, 36, 40, 88)
$generalLayout = New-Layout $generalPage $generalRows
$generalPage.AutoScroll = $true
$generalLayout.Dock = 'Top'
$generalLayout.Height = ($generalRows | Measure-Object -Sum).Sum + $generalLayout.Padding.Vertical
$dllBar = Add-Bar $generalLayout 0
[void](Add-Label $dllBar 'SDL3.dll')
$dll = Add-TextBox $dllBar 430 $SdlPath
$dll.AccessibleName = $ui.SdlPath
Add-Button $dllBar $ui.Browse {
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    try {
        $dialog.Filter = $ui.DllFilter
        if ($dialog.ShowDialog($form) -eq 'OK') {
            $probe = [DesktopController.Agent.ControllerDiagnostic+ControlCapture]::new($dialog.FileName, '*', $false, $false)
            $probe.Dispose()
            Save-SdlPreference $dialog.FileName
            $dll.Text = $dialog.FileName
        }
    } catch { Show-Failure $_ } finally { $dialog.Dispose() }
}
$deviceBar = Add-Bar $generalLayout 1
$anyController = Add-CheckBox $deviceBar $ui.AnyController
$anyController.Checked = $true
$device = Add-TextBox $deviceBar 160 ''
$device.Enabled = $false
$device.AccessibleName = $ui.ControllerFilter
$anyController.Add_CheckedChanged({
    $device.Enabled = -not $anyController.Checked
    $state.Modified = $true
})
$generic = Add-CheckBox $deviceBar $ui.GenericButtons
$stickBar = Add-Bar $generalLayout 2
$swapSticks = Add-CheckBox $stickBar $ui.Swap
$stickRoles = Add-Label $stickBar ''
$swapSticks.Add_CheckedChanged({
    $stickRoles.Text = if ($swapSticks.Checked) { $ui.Swapped }
        else { $ui.Normal }
    $state.Modified = $true
})
[void](Add-Label (Add-Bar $generalLayout 3) $ui.AccelerationHelp)
$stickSettings = @{}
foreach ($side in @('left', 'right')) {
    $bar = if ($side -eq 'left') { Add-Bar $generalLayout 4 } else { Add-Bar $generalLayout 5 }
    $label = if ($side -eq 'left') { $ui.LeftStick } else { $ui.RightStick }
    [void](Add-Label $bar $label)
    [void](Add-Label $bar $ui.DeadZone)
    $deadZone = Add-TextBox $bar 63 '0.20'
    $deadZone.AccessibleName = ($ui.DeadZoneName -f ($label))
    [void](Add-Label $bar $ui.Acceleration)
    $acceleration = Add-TextBox $bar 63 '1'
    $acceleration.AccessibleName = ($ui.AccelName -f ($label))
    $stickSettings[$side] = @{ DeadZone = $deadZone; Acceleration = $acceleration }
}
$speedBar = Add-Bar $generalLayout 6
[void](Add-Label $speedBar $ui.CursorSpeed)
$cursorSpeed = Add-TextBox $speedBar 70 '900'
$cursorSpeed.AccessibleName = $ui.CursorSpeedName
[void](Add-Label $speedBar $ui.ScrollSpeed)
$scrollSpeed = Add-TextBox $speedBar 62 '12'
$scrollSpeed.AccessibleName = $ui.ScrollSpeedName

$startupBar = Add-Bar $generalLayout 7
$startupEnabled = Add-CheckBox $startupBar $ui.StartAtSignIn
$startupEnabled.Checked = [IO.File]::Exists($startupShortcut)
Add-Button $startupBar $ui.SaveStartup {
    try { Save-StartupSettings } catch { Show-Failure $_ }
}
[void](Add-Label (Add-Bar $generalLayout 8) $ui.StartupHelp)

$foregroundBar = Add-Bar $generalLayout 9
$foregroundEnabled = Add-CheckBox $foregroundBar $ui.SuspendDesktop
Add-Button $foregroundBar $ui.AddExecutable {
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    try {
        $dialog.Filter = $ui.ExecutableFilter
        $dialog.Multiselect = $true
        if ($dialog.ShowDialog($form) -eq 'OK') {
            $names = @($foregroundExecutables.Lines | Where-Object { $_.Trim() } | ForEach-Object { $_.Trim() })
            foreach ($path in $dialog.FileNames) {
                $name = [IO.Path]::GetFileName($path)
                if ($names -notcontains $name) { $names += $name }
            }
            $foregroundExecutables.Lines = [string[]]$names
        }
    } finally { $dialog.Dispose() }
}
$executableBar = Add-Bar $generalLayout 10
[void](Add-Label $executableBar $ui.ExecutableList)
$foregroundExecutables = Add-TextBox $executableBar 405 ''
$foregroundExecutables.AccessibleName = $ui.ExecutableList
$foregroundExecutables.Multiline = $true
$foregroundExecutables.Height = 75
$foregroundExecutables.ScrollBars = 'Vertical'
$foregroundExecutables.AcceptsReturn = $true

$desktopLayout = New-Layout $desktopPage @(40, 40, 78, 35, 0, 80)
$desktopOn = Add-CheckBox (Add-Bar $desktopLayout 0) $ui.DesktopOn
$toggleBar = Add-Bar $desktopLayout 1
[void](Add-Label $toggleBar $ui.ToggleHelp)
$toggleBox = [Windows.Forms.ListBox]::new()
$toggleBox.AccessibleName = $ui.ToggleList
$toggleBox.Dock = 'Fill'
$desktopLayout.Controls.Add($toggleBox, 0, 2)
$toggleTools = Add-Bar $desktopLayout 3
$toggleInput = Add-TextBox $toggleTools 145 ''
$toggleInput.AccessibleName = $ui.ToggleControl
Add-Button $toggleTools $ui.AddControl {
    $control = $toggleInput.Text.Trim()
    if ($control -and -not $toggleBox.Items.Contains($control)) {
        $toggleBox.SelectedIndex = $toggleBox.Items.Add($control)
        $state.Modified = $true
    }
    $toggleInput.Clear()
}
Add-Button $toggleTools $ui.DetectAdd {
    try { Start-Capture $toggleBox } catch { Show-Failure $_ }
}
Add-Button $toggleTools $ui.RemoveControl {
    if ($toggleBox.SelectedIndex -ge 0) {
        $toggleBox.Items.RemoveAt($toggleBox.SelectedIndex)
        $state.Modified = $true
    }
}

$shiftLayout = New-Layout $shiftPage @(40, 42, 0, 80)
$shiftOn = Add-CheckBox (Add-Bar $shiftLayout 0) $ui.ShiftOn
$shiftBar = Add-Bar $shiftLayout 1
[void](Add-Label $shiftBar $ui.HoldButton)
$shiftControl = Add-TextBox $shiftBar 150 ''
$shiftControl.AccessibleName = $ui.ShiftButton
Add-Button $shiftBar $ui.DetectButton {
    try { Start-Capture $shiftControl -ButtonsOnly } catch { Show-Failure $_ }
}

function New-MapEditor($Parent, [int] $GridRow) {
    $grid = [Windows.Forms.DataGridView]::new()
    $grid.Dock = 'Fill'
    $grid.AutoSizeColumnsMode = 'Fill'
    $grid.AllowUserToAddRows = $false
    $grid.AllowUserToDeleteRows = $false
    $grid.ReadOnly = $true
    $grid.RowHeadersVisible = $false
    $grid.MultiSelect = $false
    $grid.SelectionMode = 'FullRowSelect'
    $grid.BackgroundColor = [Drawing.SystemColors]::Window
    foreach ($title in @($ui.Control, $ui.Action, $ui.Keys, $ui.Mode)) {
        $column = [Windows.Forms.DataGridViewTextBoxColumn]::new()
        $column.HeaderText = $title
        $column.SortMode = 'NotSortable'
        [void]$grid.Columns.Add($column)
    }
    $Parent.Controls.Add($grid, 0, $GridRow)
    $editor = [Windows.Forms.FlowLayoutPanel]::new()
    $editor.Dock = 'Fill'
    $editor.FlowDirection = 'TopDown'
    $editor.WrapContents = $false
    $Parent.Controls.Add($editor, 0, ($GridRow + 1))
    $tools = [Windows.Forms.FlowLayoutPanel]::new()
    $tools.AutoSize = $true
    $tools.WrapContents = $false
    $fields = [Windows.Forms.FlowLayoutPanel]::new()
    $fields.AutoSize = $true
    $fields.WrapContents = $false
    $editor.Controls.Add($tools)
    $editor.Controls.Add($fields)
    Add-Button $tools $ui.AddBinding { Add-MapRow (Get-ActiveMap) '' $ui.Keys '' 'tap' -Select }
    Add-Button $tools $ui.RemoveBinding {
        $map = Get-ActiveMap
        if ($map.Grid.CurrentRow) { $map.Grid.Rows.Remove($map.Grid.CurrentRow) }
    }
    [void](Add-Label $fields $ui.Control)
    $control = Add-TextBox $fields 120 ''
    $control.AccessibleName = $ui.BindingControl
    Add-Button $fields $ui.Detect {
        try {
            $map = Get-ActiveMap
            if ($map.Grid.CurrentRow) { Start-Capture $map.Control }
        } catch { Show-Failure $_ }
    }
    $action = Add-Choice $fields $ui.Action 150 @($ui.Keys, $ui.LeftClick, $ui.RightClick, $ui.Keyboard)
    $keyFields = [Windows.Forms.FlowLayoutPanel]::new()
    $keyFields.AutoSize = $true
    $keyFields.WrapContents = $false
    $fields.Controls.Add($keyFields)
    [void](Add-Label $keyFields $ui.Keys)
    $keys = Add-TextBox $keyFields 114 ''
    $keys.AccessibleName = $ui.KeyCombo
    $mode = Add-Choice $keyFields $ui.Mode 100 @($ui.Tap, $ui.Hold)
    $map = @{
        Grid = $grid; Fields = $fields; KeyFields = $keyFields; Control = $control
        Action = $action; Keys = $keys; Mode = $mode
    }
    foreach ($view in @($grid, $control, $action, $keys, $mode)) { $view.Tag = $map }
    $grid.Add_CurrentCellChanged({ param($sender, $eventArgs) Sync-MapEditor $sender.Tag })
    $grid.Add_RowsRemoved({ $state.Modified = $true })
    $control.Add_TextChanged({ param($sender, $eventArgs) Update-MapRow $sender.Tag })
    $action.Add_SelectionChangeCommitted({ param($sender, $eventArgs) Update-MapRow $sender.Tag })
    $keys.Add_TextChanged({ param($sender, $eventArgs) Update-MapRow $sender.Tag })
    $mode.Add_SelectionChangeCommitted({ param($sender, $eventArgs) Update-MapRow $sender.Tag })
    Sync-MapEditor $map
    return $map
}

function Get-ActiveMap {
    if ($tabs.SelectedTab -eq $shiftPage) { return $shiftMapEditor }
    return $desktopMapEditor
}

function Sync-MapEditor($Map) {
    $row = $Map.Grid.CurrentRow
    $Map.Fields.Enabled = $null -ne $row
    $Map.KeyFields.Visible = $null -ne $row -and $row.Cells[1].Value -eq $ui.Keys
    if (-not $row) { return }
    $state.UpdatingEditor = $true
    try {
        $Map.Control.Text = $row.Cells[0].Value
        $Map.Action.SelectedIndex = $Map.Action.Items.IndexOf([string]$row.Cells[1].Value)
        $Map.Keys.Text = $row.Cells[2].Value
        $Map.Mode.SelectedIndex = [int]($row.Cells[3].Value -eq 'hold')
    } finally { $state.UpdatingEditor = $false }
}

function Update-MapRow($Map) {
    if ($state.UpdatingEditor -or -not $Map.Grid.CurrentRow) { return }
    $row = $Map.Grid.CurrentRow
    $row.Cells[0].Value = $Map.Control.Text
    $row.Cells[1].Value = [string]$Map.Action.SelectedItem
    $row.Cells[2].Value = $Map.Keys.Text
    $row.Cells[3].Value = if ($Map.Mode.SelectedIndex -eq 1) { 'hold' } else { 'tap' }
    $Map.KeyFields.Visible = $row.Cells[1].Value -eq $ui.Keys
    $state.Modified = $true
}

function Add-MapRow($Map, [string] $Control, [string] $Action, [string] $Keys, [string] $Mode, [switch] $Select) {
    $row = [Windows.Forms.DataGridViewRow]::new()
    $row.CreateCells($Map.Grid, [object[]]@($Control, $Action, $Keys, $Mode))
    $index = $Map.Grid.Rows.Add($row)
    if ($Select) {
        $Map.Grid.CurrentCell = $Map.Grid.Rows[$index].Cells[0]
        $state.Modified = $true
        $Map.Control.Focus() | Out-Null
    }
}

$desktopMapEditor = New-MapEditor $desktopLayout 4
$shiftMapEditor = New-MapEditor $shiftLayout 2

$footer = Add-Bar $layout 3
$footer.FlowDirection = 'TopDown'
$status = Add-Label $footer ''
$agentStatus = Add-Label $footer ''

function Open-Profile([string] $Path, [string] $Destination = $Path) {
    [DesktopController.Agent.ControllerDiagnostic]::ValidateAgentProfile($Path)
    $xml = [Xml.XmlDocument]::new()
    $xml.XmlResolver = $null
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = 'Prohibit'
    $settings.IgnoreComments = $true
    $settings.IgnoreWhitespace = $true
    $reader = [Xml.XmlReader]::Create($Path, $settings)
    try { $xml.Load($reader) } finally { $reader.Dispose() }
    $root = $xml.DocumentElement
    $savedFilter = $root.GetAttribute('device')
    $anyController.Checked = $savedFilter -eq '*'
    $device.Text = if ($anyController.Checked) { '' } else { $savedFilter }
    $desktopOn.Checked = [bool]::Parse($root.GetAttribute('desktopOnStart'))
    $toggleBox.Items.Clear()
    foreach ($node in $root.SelectNodes('toggle/control')) { [void]$toggleBox.Items.Add($node.GetAttribute('id')) }
    $shift = $root.SelectSingleNode('shift')
    $shiftOn.Checked = $null -ne $shift -and $shift.GetAttribute('enabled') -ne 'false'
    $shiftControl.Text = if ($shift) { $shift.GetAttribute('control') } else { '' }
    $foreground = $root.SelectSingleNode('foregroundSuspension')
    $foregroundEnabled.Checked = $null -ne $foreground -and [bool]::Parse($foreground.GetAttribute('enabled'))
    $foregroundExecutables.Lines = [string[]]@(
        foreach ($node in $root.SelectNodes('foregroundSuspension/executable')) { $node.GetAttribute('name') }
    )

    $cursor = $root.SelectSingleNode('desktop/cursor')
    $scroll = $root.SelectSingleNode('desktop/scroll')
    $swapped = if ($cursor) { $cursor.GetAttribute('stick') -eq 'right' }
        elseif ($scroll) { $scroll.GetAttribute('stick') -eq 'left' } else { $false }
    $swapSticks.Checked = $swapped
    $stickRoles.Text = if ($swapped) { $ui.Swapped }
        else { $ui.Normal }
    $cursorSide, $scrollSide = if ($swapped) { 'right', 'left' } else { 'left', 'right' }
    $stickSettings[$cursorSide].DeadZone.Text = if ($cursor) { $cursor.GetAttribute('deadZone') } else { '0.20' }
    $stickSettings[$scrollSide].DeadZone.Text = if ($scroll) { $scroll.GetAttribute('deadZone') } else { '0.25' }
    $cursorSpeed.Text = if ($cursor) { $cursor.GetAttribute('speed') } else { '900' }
    $scrollSpeed.Text = if ($scroll) { $scroll.GetAttribute('speed') } else { '12' }
    $stickSettings[$cursorSide].Acceleration.Text = if ($cursor -and $cursor.HasAttribute('acceleration')) {
        $cursor.GetAttribute('acceleration')
    } else { '1' }
    $stickSettings[$scrollSide].Acceleration.Text = if ($scroll -and $scroll.HasAttribute('acceleration')) {
        $scroll.GetAttribute('acceleration')
    } else { '1' }

    $desktopMapEditor.Grid.Rows.Clear()
    $shiftMapEditor.Grid.Rows.Clear()
    foreach ($node in $root.SelectNodes('desktop/* | shiftMap/*')) {
        $map = if ($node.ParentNode.Name -eq 'desktop') { $desktopMapEditor } else { $shiftMapEditor }
        switch ($node.Name) {
            'bind' { Add-MapRow $map $node.GetAttribute('control') $ui.Keys $node.GetAttribute('keys') $node.GetAttribute('mode') }
            'leftClick' { Add-MapRow $map $node.GetAttribute('control') $ui.LeftClick '' '' }
            'rightClick' { Add-MapRow $map $node.GetAttribute('control') $ui.RightClick '' '' }
            'keyboard' { Add-MapRow $map $node.GetAttribute('control') $ui.Keyboard '' '' }
        }
    }
    foreach ($map in @($desktopMapEditor, $shiftMapEditor)) {
        if ($map.Grid.Rows.Count) { $map.Grid.CurrentCell = $map.Grid.Rows[0].Cells[0] }
        Sync-MapEditor $map
    }
    $state.Path = $Destination
    $invalidFilter = $savedFilter -ne '*' -and $savedFilter.Contains('*')
    $state.RequiresSave = $Path -eq $Destination -and ($invalidFilter -or $root.GetAttribute('dedicatedSticks') -ne 'true')
    $state.Modified = $Path -ne $Destination
    $form.Text = ($ui.ProfileTitle -f ([IO.Path]::GetFileName($Destination)))
    $status.Text = if ($invalidFilter) { $ui.ControllerRequired }
        elseif ($state.Modified) { $ui.DefaultsLoaded } else { ($ui.Opened -f ($Destination)) }
}

function Add-Element($Parent, [string] $Name, [hashtable] $Attributes) {
    $element = $Parent.OwnerDocument.CreateElement($Name)
    foreach ($attribute in $Attributes.GetEnumerator()) { $element.SetAttribute($attribute.Key, $attribute.Value) }
    [void]$Parent.AppendChild($element)
    return $element
}

function Get-ControllerFilter {
    if ($anyController.Checked) { return '*' }
    $filter = $device.Text.Trim()
    if (-not $filter -or $filter.Contains('*')) { throw $ui.ControllerRequired }
    return $filter
}

function New-ProfileDocument {
    $xml = [Xml.XmlDocument]::new()
    $root = $xml.CreateElement('profile')
    [void]$xml.AppendChild($root)
    $root.SetAttribute('desktopOnStart', $desktopOn.Checked.ToString().ToLowerInvariant())
    $root.SetAttribute('device', (Get-ControllerFilter))
    $root.SetAttribute('dedicatedSticks', 'true')
    $foreground = Add-Element $root 'foregroundSuspension' @{ enabled = $foregroundEnabled.Checked.ToString().ToLowerInvariant() }
    foreach ($name in $foregroundExecutables.Lines) {
        if ($name.Trim()) { [void](Add-Element $foreground 'executable' @{ name = $name.Trim() }) }
    }
    $toggle = Add-Element $root 'toggle' @{}
    foreach ($control in $toggleBox.Items) { [void](Add-Element $toggle 'control' @{ id = $control }) }
    $shiftAttributes = @{ enabled = $shiftOn.Checked.ToString().ToLowerInvariant() }
    if ($shiftControl.Text.Trim()) { $shiftAttributes.control = $shiftControl.Text.Trim() }
    [void](Add-Element $root 'shift' $shiftAttributes)
    $desktop = Add-Element $root 'desktop' @{}
    $shiftMap = Add-Element $root 'shiftMap' @{}
    $cursorSide, $scrollSide = if ($swapSticks.Checked) { 'right', 'left' } else { 'left', 'right' }
    foreach ($stick in @(
        @{ Name = 'cursor'; Side = $cursorSide; Speed = $cursorSpeed.Text },
        @{ Name = 'scroll'; Side = $scrollSide; Speed = $scrollSpeed.Text }
    )) {
        $settings = $stickSettings[$stick.Side]
        [void](Add-Element $desktop $stick.Name @{
            stick = $stick.Side
            deadZone = $settings.DeadZone.Text.Trim().Replace(',', '.')
            acceleration = $settings.Acceleration.Text.Trim().Replace(',', '.')
            speed = $stick.Speed.Trim().Replace(',', '.')
        })
    }
    foreach ($map in @(
        @{ Editor = $desktopMapEditor; Element = $desktop },
        @{ Editor = $shiftMapEditor; Element = $shiftMap }
    )) {
        foreach ($row in $map.Editor.Grid.Rows) {
            $control, $action, $keys, $mode = @(foreach ($cell in $row.Cells) { ([string]$cell.Value).Trim() })
            switch ($action) {
                { $_ -eq $ui.Keys } { [void](Add-Element $map.Element 'bind' @{ control = $control; keys = $keys; mode = $mode }) }
                { $_ -eq $ui.LeftClick } { [void](Add-Element $map.Element 'leftClick' @{ control = $control }) }
                { $_ -eq $ui.RightClick } { [void](Add-Element $map.Element 'rightClick' @{ control = $control }) }
                { $_ -eq $ui.Keyboard } { [void](Add-Element $map.Element 'keyboard' @{ control = $control }) }
            }
        }
    }
    return ,$xml
}

function Write-Profile([string] $Path) {
    if ($Path -and [string]::Equals([IO.Path]::GetFullPath($Path), $baseProfile, [StringComparison]::OrdinalIgnoreCase)) {
        throw $ui.ProtectDefaults
    }
    $xml = New-ProfileDocument
    $folder = if ($Path) { [IO.Path]::GetDirectoryName($Path) } else { [IO.Path]::GetTempPath() }
    $temp = Join-Path $folder ([guid]::NewGuid().ToString() + '.xml')
    try {
        $xml.Save($temp)
        [DesktopController.Agent.ControllerDiagnostic]::ValidateAgentProfile($temp)
        if ($Path) {
            if ([IO.File]::Exists($Path)) { [IO.File]::Replace($temp, $Path, [NullString]::Value) }
            else { [IO.File]::Move($temp, $Path) }
        }
    } finally { [IO.File]::Delete($temp) }
}

function Get-SdlFile {
    if (-not $dll.Text.Trim()) { throw $ui.SelectDll }
    $file = Get-Item -LiteralPath $dll.Text.Trim()
    if ($file.PSIsContainer -or $file.Extension -ne '.dll') { throw $ui.InvalidDll }
    return $file.FullName
}

function Save-SdlPreference([string] $Path) {
    [void][IO.Directory]::CreateDirectory($runtime)
    [IO.File]::WriteAllText($sdlPreference, $Path)
}

function Save-StartupSettings {
    if ($startupEnabled.Checked) {
        if ($state.Modified -or $state.RequiresSave) { throw $ui.SaveFirst }
        $path = Get-SdlFile
        $probe = [DesktopController.Agent.ControllerDiagnostic+ControlCapture]::new($path, '*', $false, $false)
        $probe.Dispose()
        [DesktopController.Agent.ControllerDiagnostic]::ValidateAgentProfile($state.Path)
        Set-AgentStartupShortcut $startupShortcut $true $path $state.Path
        Save-SdlPreference $path
        $status.Text = $ui.StartupEnabled -f ([IO.Path]::GetFileName($state.Path))
    } else {
        Set-AgentStartupShortcut $startupShortcut $false
        $status.Text = $ui.StartupDisabled
    }
}

function Confirm-Discard {
    if (-not $state.Modified) { return $true }
    return [Windows.Forms.MessageBox]::Show($form, $ui.Discard,
        $ui.Title, 'YesNo', 'Question', 'Button2') -eq 'Yes'
}

function Stop-Capture {
    if (-not $state.Capture) { return }
    try { $state.Capture.Dispose() }
    finally {
        $state.Capture = $null
        $state.CaptureTarget = $null
        $captureLock.ReleaseMutex()
        $profileBar.Enabled = $true
        $agentBar.Enabled = $true
        $tabs.Enabled = $true
    }
}

function Start-Capture($Target, [switch] $ButtonsOnly) {
    $filter = Get-ControllerFilter
    $path = Get-SdlFile
    try { $owns = $captureLock.WaitOne(500) }
    catch [Threading.AbandonedMutexException] { $owns = $true }
    if (-not $owns) { throw $ui.CaptureBusy }
    try {
        $state.Capture = [DesktopController.Agent.ControllerDiagnostic+ControlCapture]::new(
            $path, $filter, $ButtonsOnly.IsPresent, $generic.Checked, $true)
    } catch { $captureLock.ReleaseMutex(); throw }
    $state.CaptureTarget = $Target
    $state.Deadline = [datetime]::UtcNow.AddSeconds(12)
    $profileBar.Enabled = $false
    $agentBar.Enabled = $false
    $tabs.Enabled = $false
    $status.Text = $ui.Looking
}

function Start-Agent([switch] $Restart) {
    if ($state.RequiresSave) { throw $ui.Migration }
    $path = Get-SdlFile
    $probe = [DesktopController.Agent.ControllerDiagnostic+ControlCapture]::new($path, '*', $false, $false)
    try { $version = $probe.Version } finally { $probe.Dispose() }
    Save-SdlPreference $path
    $previousAgent = $null
    $mutex = $null
    $stop = $null
    $owns = $false
    $wait = 0
    try {
        $name = 'Local\DesktopController.ResidentAgent'
        if ([Threading.Mutex]::TryOpenExisting($name, [ref]$mutex)) {
            if ([Threading.EventWaitHandle]::TryOpenExisting(
                [DesktopController.Agent.ControllerDiagnostic]::ManagedStopName, [ref]$stop)) {
                if (-not $Restart) { $status.Text = $ui.AlreadyRunning; return }
                $previousAgent = Get-RecordedAgentProcess $agentLog
                [void]$stop.Set()
                $stop.Dispose()
                $stop = $null
                $wait = 4000
            } else { $wait = 0 }
            try { $owns = $mutex.WaitOne($wait) }
            catch [Threading.AbandonedMutexException] { $owns = $true }
            if (-not $owns) {
                if ($wait) { throw $ui.StopTimeout }
                throw $ui.ConsoleAgent
            }
            if ($previousAgent -and -not $previousAgent.WaitForExit(4000)) { throw $ui.StopTimeout }
        }
    } finally {
        if ($stop) { $stop.Dispose() }
        if ($owns) { $mutex.ReleaseMutex() }
        if ($mutex) { $mutex.Dispose() }
        if ($previousAgent) { $previousAgent.Dispose() }
    }

    if ($state.Process) { $state.Process.Dispose() }
    $state.Process = Start-ManagedAgentProcess $path $state.Path $runtime
    $status.Text = ("Starting the agent with SDL {0}…" -f $version)
}

Add-Button $profileBar $ui.Open {
    if (-not (Confirm-Discard)) { return }
    $dialog = [Windows.Forms.OpenFileDialog]::new()
    try {
        $dialog.Filter = $ui.ProfileFilter
        if ($dialog.ShowDialog($form) -eq 'OK') { Open-Profile $dialog.FileName }
    } catch { Show-Failure $_ } finally { $dialog.Dispose() }
}
Add-Button $profileBar $ui.SaveAs {
    $dialog = [Windows.Forms.SaveFileDialog]::new()
    try {
        $dialog.Filter = $ui.ProfileFilter
        $dialog.FileName = [IO.Path]::GetFileName($state.Path)
        if ($dialog.ShowDialog($form) -eq 'OK') {
            Write-Profile $dialog.FileName
            Open-Profile $dialog.FileName
            $status.Text = ($ui.SavedPath -f ($state.Path))
        }
    } catch { Show-Failure $_ } finally { $dialog.Dispose() }
}
Add-Button $profileBar $ui.Save {
    try {
        Write-Profile $state.Path
        $state.Modified = $false
        $state.RequiresSave = $false
        $status.Text = $ui.Saved
    } catch { Show-Failure $_ }
}
Add-Button $profileBar $ui.Reset {
    if (-not (Confirm-Discard)) { return }
    try {
        Open-Profile $baseProfile $state.Path
        $state.RequiresSave = $true
        $state.Modified = $true
        $status.Text = $ui.DefaultsLoaded
    } catch { Show-Failure $_ }
}
Add-Button $agentBar $ui.Start {
    try { Start-Agent } catch { Show-Failure $_ }
}
Add-Button $agentBar $ui.Apply {
    try {
        if ($state.Modified) { throw $ui.SaveFirst }
        Start-Agent -Restart
    } catch { Show-Failure $_ }
}
Add-Button $agentBar $ui.Stop {
    $stop = $null
    try {
        if ([Threading.EventWaitHandle]::TryOpenExisting(
            [DesktopController.Agent.ControllerDiagnostic]::ManagedStopName, [ref]$stop)) {
            [void]$stop.Set()
            $status.Text = $ui.Stopping
        } else { $status.Text = $ui.Inactive }
    } catch { Show-Failure $_ } finally { if ($stop) { $stop.Dispose() } }
}
Add-Button $agentBar $ui.TestVibration {
    $test = $null
    try {
        if ([Threading.EventWaitHandle]::TryOpenExisting(
            [DesktopController.Agent.ControllerDiagnostic]::VibrationTestName, [ref]$test)) {
            [void]$test.Set()
            $status.Text = $ui.VibrationRequested
        } else { $status.Text = $ui.VibrationUnavailable }
    } catch { Show-Failure $_ } finally { if ($test) { $test.Dispose() } }
}
foreach ($field in @($device, $shiftControl, $cursorSpeed, $scrollSpeed, $foregroundExecutables,
    $stickSettings.left.DeadZone, $stickSettings.left.Acceleration,
    $stickSettings.right.DeadZone, $stickSettings.right.Acceleration)) {
    $field.Add_TextChanged({ $state.Modified = $true })
}
$desktopOn.Add_CheckedChanged({ $state.Modified = $true })
$shiftOn.Add_CheckedChanged({ $state.Modified = $true })
$foregroundEnabled.Add_CheckedChanged({ $state.Modified = $true })
$form.Add_FormClosing({
    param($sender, $eventArgs)
    if (-not (Confirm-Discard)) { $eventArgs.Cancel = $true }
})
$form.KeyPreview = $true
$form.Add_KeyDown({
    param($sender, $eventArgs)
    if ($state.Capture -and $eventArgs.KeyCode -eq 'Escape') {
        Stop-Capture
        $status.Text = $ui.Cancelled
        $eventArgs.SuppressKeyPress = $true
    }
})

$captureTimer = [Windows.Forms.Timer]::new()
$captureTimer.Interval = 25
$captureTimer.Add_Tick({
    if (-not $state.Capture) { return }
    try {
        $detected = $state.Capture.Poll()
        if ($detected) {
            if ($state.CaptureTarget -eq $toggleBox) {
                if (-not $toggleBox.Items.Contains($detected)) {
                    $toggleBox.SelectedIndex = $toggleBox.Items.Add($detected)
                    $state.Modified = $true
                }
            } else { $state.CaptureTarget.Text = $detected }
            Stop-Capture
            $status.Text = ($ui.Detected -f ($detected))
        } elseif ([datetime]::UtcNow -ge $state.Deadline) {
            Stop-Capture
            $status.Text = $ui.NoInput
        } elseif ($state.Capture.DeviceName) {
            $status.Text = ($ui.CaptureReady -f ($state.Capture.DeviceName))
        }
    } catch { Stop-Capture; Show-Failure $_ }
})
$statusTimer = [Windows.Forms.Timer]::new()
$statusTimer.Interval = 400
$statusTimer.Add_Tick({
    $stop = $null
    if ([Threading.EventWaitHandle]::TryOpenExisting(
        [DesktopController.Agent.ControllerDiagnostic]::ManagedStopName, [ref]$stop)) {
        $stop.Dispose()
        $line = Get-Content -LiteralPath $agentLog -TotalCount 1 -ErrorAction SilentlyContinue
        $agentStatus.Text = if ($line) { ($ui.AgentDetails -f ($line)) } else { $ui.Starting }
    } elseif (($state.Process -and $state.Process.HasExited) -or [IO.File]::Exists($startupShortcut)) {
        $errorLine = Get-Content -LiteralPath $agentError -First 1 -ErrorAction SilentlyContinue
        $agentStatus.Text = if ($errorLine) { ($ui.AgentError -f ($errorLine)) } else { $ui.Stopped }
    } else { $agentStatus.Text = $ui.Inactive }
})

try {
    if (-not $Profile) {
        [void][IO.Directory]::CreateDirectory($runtime)
        $Profile = Join-Path $runtime 'Profile.xml'
        if (-not [IO.File]::Exists($Profile)) { [IO.File]::Copy($baseProfile, $Profile) }
    }
    Open-Profile (Get-Item -LiteralPath $Profile).FullName
    $captureTimer.Start()
    $statusTimer.Start()
    [void]$form.ShowDialog()
} finally {
    $captureTimer.Dispose()
    $statusTimer.Dispose()
    Stop-Capture
    $captureLock.Dispose()
    $form.Dispose()
    if ($state.Process) { $state.Process.Dispose() }
}

