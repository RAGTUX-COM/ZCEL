# Has Excel for Windows make form-controls.xlsx: every form control a sheet
# can hold, linked to cells, in several states, and prints what each does to
# its cell when its value is set, which is what a click on it does.
#
#   pwsh tools/oracle/windows/make-form-controls.ps1 [-Out dir] [-Pdf dir]
#
# Run scrub.py on the book before committing it.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Pdf
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 300
try {
    $wb = $x.Workbooks.Add()
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Controls'
    $i = 1
    foreach ($fruit in 'Apple', 'Banana', 'Cherry', 'Damson', 'Elderberry', 'Fig', 'Grape', 'Hazelnut', 'Ice plant', 'Jujube') { $s.Range("Z$i").Value2 = $fruit; $i++ }
    function Control($kind, $name, $left, $top, $width, $height) {
        $c = $s.Shapes.AddFormControl($kind, $left, $top, $width, $height); $c.Name = $name; $c
    }
    # Kinds: 0 button, 1 check box, 2 drop down, 4 group box, 5 label,
    # 6 list box, 7 option button, 8 scroll bar, 9 spinner.
    $c = Control 0 'A button' 20 20 90 24; $c.TextFrame.Characters().Text = 'Press me'
    $c = Control 1 'Check off' 20 60 90 18; $c.ControlFormat.LinkedCell = '$K$1'; $c.TextFrame.Characters().Text = 'Off'
    $c = Control 1 'Check on' 20 80 90 18; $c.ControlFormat.LinkedCell = 'Controls!$K$2'; $c.ControlFormat.Value = 1; $c.TextFrame.Characters().Text = 'On'
    $c = Control 1 'Check mixed' 20 100 90 18; $c.ControlFormat.LinkedCell = '$K$3'; $c.ControlFormat.Value = 2; $c.TextFrame.Characters().Text = 'Mixed'
    $c = Control 1 'Check raised' 20 120 90 18; $c.OLEFormat.Object.Display3DShading = $true; $c.TextFrame.Characters().Text = 'Raised'
    $c = Control 5 'A label' 20 145 90 18; $c.TextFrame.Characters().Text = 'Some words'
    $c = Control 4 'Box one' 130 50 110 70; $c.TextFrame.Characters().Text = 'First'
    $c = Control 7 'One a' 140 65 80 18; $c.ControlFormat.LinkedCell = '$K$5'; $c.TextFrame.Characters().Text = 'One a'
    $c = Control 7 'One b' 140 85 80 18; $c.ControlFormat.Value = 1; $c.TextFrame.Characters().Text = 'One b'
    $c = Control 4 'Box two' 130 130 110 70; $c.TextFrame.Characters().Text = 'Second'
    $c = Control 7 'Two a' 140 145 80 18; $c.ControlFormat.LinkedCell = '$K$6'; $c.ControlFormat.Value = 1; $c.TextFrame.Characters().Text = 'Two a'
    $c = Control 7 'Two b' 140 165 80 18; $c.TextFrame.Characters().Text = 'Two b'
    $c = Control 7 'Free a' 130 210 80 18; $c.ControlFormat.LinkedCell = '$K$7'; $c.TextFrame.Characters().Text = 'Free a'
    $c = Control 7 'Free b' 130 230 80 18; $c.TextFrame.Characters().Text = 'Free b'
    $c = Control 6 'List single' 260 20 90 80; $c.ControlFormat.ListFillRange = '$Z$1:$Z$10'; $c.ControlFormat.LinkedCell = '$K$8'; $c.ControlFormat.Value = 3
    $c = Control 6 'List multi' 260 110 90 80; $c.ControlFormat.ListFillRange = '$Z$1:$Z$10'; $c.ControlFormat.LinkedCell = '$K$9'; $c.ControlFormat.MultiSelect = 2
    $c.OLEFormat.Object.Selected(2) = $true; $c.OLEFormat.Object.Selected(4) = $true
    $c = Control 6 'List extended' 260 200 90 60; $c.ControlFormat.ListFillRange = '$Z$1:$Z$3'; $c.ControlFormat.MultiSelect = 3; $c.OLEFormat.Object.Display3DShading = $true
    $c = Control 2 'Combo' 370 20 90 18; $c.ControlFormat.ListFillRange = '$Z$1:$Z$10'; $c.ControlFormat.LinkedCell = '$K$10'; $c.ControlFormat.DropDownLines = 5; $c.ControlFormat.Value = 2
    $c = Control 2 'Combo empty' 370 50 90 18; $c.ControlFormat.ListFillRange = '$Z$1:$Z$10'; $c.ControlFormat.LinkedCell = '$K$11'
    $c = Control 9 'Spin' 370 80 18 36; $f = $c.ControlFormat; $f.LinkedCell = '$K$12'; $f.Min = 5; $f.Max = 50; $f.SmallChange = 5; $f.Value = 20
    $c = Control 8 'Scroll down' 400 80 16 110; $f = $c.ControlFormat; $f.LinkedCell = '$K$13'; $f.Min = 0; $f.Max = 100; $f.SmallChange = 1; $f.LargeChange = 10; $f.Value = 30
    $c = Control 8 'Scroll across' 370 210 110 16; $f = $c.ControlFormat; $f.LinkedCell = '$K$14'; $f.Min = 0; $f.Max = 100; $f.SmallChange = 2; $f.LargeChange = 20; $f.Value = 75; $c.OLEFormat.Object.Display3DShading = $true
    $c = Control 1 'Filled' 20 170 90 18; $c.Fill.ForeColor.RGB = 0x00FFFF; $c.Line.Visible = -1; $c.Line.ForeColor.RGB = 0x0000FF; $c.TextFrame.Characters().Text = 'Filled'
    $c = Control 1 'Locked off' 20 195 90 18; $c.Locked = $false; $c.TextFrame.Characters().Text = 'Unlocked'; $c.Placement = 2
    $c = Control 0 'Styled button' 20 220 90 24; $c.TextFrame.Characters().Text = 'Two words'; $c.TextFrame.Characters(1, 3).Font.Bold = $true; $c.TextFrame.Characters(1, 3).Font.Color = 0x0000FF
    $wb.SaveAs("$Out\form-controls.xlsx", 51)

    function Cells { (1..14 | ForEach-Object { $v = $s.Range("K$_").Value2; if ($null -eq $v) { '-' } elseif ($s.Range("K$_").Text -like '#*') { $s.Range("K$_").Text } else { $v } }) -join ' ' }
    "start            $(Cells)"
    foreach ($step in ('Check off', 1), ('Check off', 2), ('Check off', -4146), ('One a', 1), ('One b', 1), ('Two b', 1), ('Free b', 1), ('Free a', 1), ('List single', 1), ('List multi', 5), ('Combo', 4), ('Combo empty', 1), ('Spin', 25), ('Scroll down', 31), ('Scroll across', 100)) {
        try { $s.Shapes($step[0]).ControlFormat.Value = $step[1]; "$($step[0]) = $($step[1])".PadRight(17) + (Cells) } catch { "$($step[0]) = $($step[1]): $($_.Exception.Message)" }
    }
    # The other way: what a cell set by hand does to its control.
    foreach ($step in ('K1', $true), ('K1', 5), ('K1', 'x'), ('K1', '=NA()'), ('K5', 2), ('K5', 9), ('K5', 0), ('K8', 20), ('K8', 4), ('K8', 0), ('K10', 7), ('K12', 7), ('K12', 500), ('K12', -4), ('K13', 12.7), ('K13', 'x')) {
        # As typed: PowerShell binds a second type to the same call badly.
        $s.Range($step[0]).Formula = [string] $step[1]
        $of = @{ K1 = 'Check off'; K5 = 'One a', 'One b'; K8 = 'List single'; K10 = 'Combo'; K12 = 'Spin'; K13 = 'Scroll down' }[$step[0]]
        "$($step[0]) <- $($step[1])".PadRight(17) + (($of | ForEach-Object { "$_ $($s.Shapes($_).ControlFormat.Value)" }) -join ', ')
    }
    if ($Pdf) {
        $wb.Close($false); $wb = $x.Workbooks.Open("$Out\form-controls.xlsx"); $s = $wb.Sheets(1)
        foreach ($port in 0..15) {
            try { $x.ActivePrinter = 'Microsoft Print to PDF on Ne{0:00}:' -f $port; break } catch {}
        }
        $p = $s.PageSetup; try { $p.PaperSize = 1 } catch {}; $p.PrintArea = '$A$1:$L$20'; $s.ExportAsFixedFormat(0, "$Pdf\controls.pdf")
    }
    $wb.Close($false)
} finally {
    Stop-OwnExcel $x
}
