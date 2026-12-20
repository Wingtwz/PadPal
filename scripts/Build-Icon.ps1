# Render the vector artwork at each Windows icon size. Run with pwsh -STA.
$manager = Join-Path (Split-Path $PSScriptRoot) 'src\manager'
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore, WindowsBase
$ink = [Windows.Media.BrushConverter]::new().ConvertFromString('#191919')
$light = [Windows.Media.Brushes]::White
# Share the open contours with the WPF header. Keep both interiors transparent.
[xml]$styles = Get-Content (Join-Path $manager 'Styles/Styles.xaml') -Raw
$mark = $styles.SelectSingleNode("//*[local-name()='Geometry' and @*[local-name()='Key']='AppMark']")
$geometry = [Windows.Media.Geometry]::Parse($mark.InnerText)
# Align the cross and wheel to pixel centres and leave the mouse clear of the pad.
$small = [Windows.Media.Geometry]::Parse('
    M 13,5 C 12.5,2 11,1.5 9,2 L 5,2 C 3,2 2.5,3 2,5 L 1,10
    C 0.5,13 2.5,14 4,12 L 6,9.5 H 7
    M 3.5,5.5 H 5.5 M 4.5,4.5 V 6.5
    M 8.5,5.5 h .01 M 10.5,4.5 h .01
    M 12,7 A 3,3 0 0 1 15,10 V 12 A 3,3 0 0 1 9,12 V 10 A 3,3 0 0 1 12,7 Z
    M 12,9.5 V 10.5')
function Write-WindowIcon($name, $taskbarBrush) {
    $frames = foreach ($size in 256,128,96,64,48,40,32,24,20,16) {
        $visual = [Windows.Media.DrawingVisual]::new()
        $dc = $visual.RenderOpen()
        $compact = $size -le 24
        $art = if ($compact) { $small } else { $geometry }
        $scale = if ($compact) { $size/16 } else { $size/64 }
        $dc.PushTransform([Windows.Media.ScaleTransform]::new($scale, $scale))
        # A double outline fills the gaps in the 16 px taskbar thumbnail.
        $width = if ($compact) { 1.25 } else { 4.4 }
        $pen = [Windows.Media.Pen]::new($taskbarBrush, $width)
        $pen.LineJoin = $pen.StartLineCap = $pen.EndLineCap = 'Round'
        $dc.DrawGeometry($null, $pen, $art)
        $dc.Pop()
        $dc.Close()
        $bitmap = [Windows.Media.Imaging.RenderTargetBitmap]::new($size,$size,96,96,[Windows.Media.PixelFormats]::Pbgra32)
        $bitmap.Render($visual)
        $encoder = [Windows.Media.Imaging.PngBitmapEncoder]::new()
        $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
        $buffer = [IO.MemoryStream]::new()
        $encoder.Save($buffer)
        [pscustomobject]@{ Size = $size; Bytes = $buffer.ToArray() }
        $buffer.Dispose()
    }

    $writer = [IO.BinaryWriter]::new([IO.File]::Create((Join-Path "$manager\Assets" $name)))
    try {
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]$frames.Count)
        $offset = 6 + 16 * $frames.Count
        foreach ($frame in $frames) {
            $writer.Write([byte]($frame.Size % 256))
            $writer.Write([byte]($frame.Size % 256))
            $writer.Write([uint16]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([int]$frame.Bytes.Length)
            $writer.Write([int]$offset)
            $offset += $frame.Bytes.Length
        }
        foreach ($frame in $frames) { $writer.Write($frame.Bytes) }
    } finally {
        $writer.Dispose()
    }
}

Write-WindowIcon 'DesktopController.ico' $ink
Write-WindowIcon 'DesktopController.Dark.ico' $light
