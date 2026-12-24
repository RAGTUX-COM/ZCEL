# Has Excel for Windows make smartart.xlsx: diagrams of several layouts,
# some with another colour set or style, and one without text. Excel saves each as its data and as a drawing
# of shapes, which is what zcel shows.
#
#   pwsh tools/oracle/windows/make-smartart.ps1 [-Out dir]
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 600
try {
    # The drawing of a diagram is made when it is shown.
    $x.Visible = $true
    $wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'SmartArt'; $s.Range('A1').Value2 = 'under a diagram'
    $layouts = @{}; foreach ($l in $x.SmartArtLayouts) { $layouts[($l.Id -split '/')[-1]] = $l }
    $n = 0
    function Diagram($layout, $texts, $color, $style) {
        $left = 10 + 330 * ($script:n % 3); $top = 10 + 240 * [math]::Floor($script:n / 3); $script:n++
        $p = $s.Shapes.AddSmartArt($layouts[$layout], $left, $top, 310, 220)
        $p.Name = $layout; $p.AlternativeText = "A diagram, $layout"
        $a = $p.SmartArt
        while ($a.AllNodes.Count -gt $texts.Count) { $a.AllNodes($a.AllNodes.Count).Delete() }
        while ($a.AllNodes.Count -lt $texts.Count) { [void] $a.AllNodes.Add() }
        for ($i = 0; $i -lt $texts.Count; $i++) { if ($texts[$i]) { $a.AllNodes($i + 1).TextFrame2.TextRange.Text = $texts[$i] } }
        if ($color) { $a.Color = $x.SmartArtColors($color) }
        if ($style) { $a.QuickStyle = $x.SmartArtQuickStyles($style) }
        $p
    }
    [void] (Diagram 'default' ('One', 'Two', 'Three', 'Four', 'Five'))
    [void] (Diagram 'process1' ('Ask', 'Measure', 'Write down') 4 3)
    [void] (Diagram 'hierarchy1' ('Top', 'Left', 'Left of it', 'Right'))
    [void] (Diagram 'cycle2' ('Spring', 'Summer', 'Autumn', 'Winter') 8)
    [void] (Diagram 'pyramid1' ('Few', 'Some more', 'All of the rest'))
    [void] (Diagram 'vList2' ('', '', ''))
    Start-Sleep 3
    $wb.SaveAs("$Out\smartart.xlsx", 51); $wb.Close($false)
    python "$PSScriptRoot\scrub.py" "$Out\smartart.xlsx"
} finally { Stop-OwnExcel $x }
