# Has Excel for Windows make equations.xlsx: a text box for every line of
# equation-cases.txt, holding the equation Excel builds up from that
# linear form, and a sheet of equations among text and in a shape.
#
#   pwsh tools/oracle/windows/make-equations.ps1 [-Out dir]
#
# Excel's object model has no equations, but it has the ribbon's commands:
# with a text box selected, EquationInsertNew puts an empty equation in it,
# the text of its math zone can then be set, and EquationProfessional
# builds it up as a space typed after it would. All of it runs in a hidden
# Excel. Run tools/oracle/windows/scrub.py on the result.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 600
try {
    $wb = $x.Workbooks.Add()
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Corpus'

    # An equation built up from `linear` in `shape`. The command answers a
    # shape that is not yet being typed in with a text box of its own, in
    # the middle of the window: that one is deleted, and it is asked again.
    function Equation($s, $shape, [string] $linear) {
        foreach ($try in 1..5) {
            $before = $s.Shapes.Count
            [void] $shape.Select()
            $x.CommandBars.ExecuteMso('EquationInsertNew')
            if ($shape.TextFrame2.TextRange.Text -like 'Type equation*') {
                $shape.TextFrame2.TextRange.MathZones(1).Text = $linear
                $x.CommandBars.ExecuteMso('EquationProfessional')
                [void] $s.Range('A1').Select()
                return
            }
            while ($s.Shapes.Count -gt $before) { $s.Shapes($s.Shapes.Count).Delete() }
            [void] $s.Range('A1').Select()
            Start-Sleep -Milliseconds 300
        }
        throw "no equation in $($shape.Name)"
    }

    $n = 0
    foreach ($line in [IO.File]::ReadAllLines("$PSScriptRoot\equation-cases.txt")) {
        if (-not $line) { continue }
        $box = $s.Shapes.AddTextbox(1, 20 + 220 * ($n % 4), 20 + 60 * [math]::Floor($n / 4), 200, 50)
        $n++
        $box.Name = "E$n"
        Equation $s $box $line
    }

    $s = $wb.Sheets.Add([Type]::Missing, $s); $s.Name = 'Kept'
    # Among text, in a line of it, and with a paragraph after.
    $box = $s.Shapes.AddTextbox(1, 20, 20, 300, 60); $box.Name = 'Inline'
    Equation $s $box 'A=\pi r^2'
    [void] $box.TextFrame2.TextRange.InsertBefore('Area: ')
    [void] $box.TextFrame2.TextRange.InsertAfter(" exactly`rA second paragraph")
    # In a shape that is no text box.
    $oval = $s.Shapes.AddShape(9, 20, 100, 200, 100); $oval.Name = 'Oval'
    Equation $s $oval 'e^(i\pi)+1=0'
    # Larger, and in a colour.
    $box = $s.Shapes.AddTextbox(1, 20, 220, 300, 80); $box.Name = 'Large'
    Equation $s $box 'x=(-b\pm\sqrt(b^2-4ac))/2a'
    $box.TextFrame2.TextRange.Font.Size = 20
    $box.TextFrame2.TextRange.Font.Fill.ForeColor.RGB = 0x0000C0

    $wb.RemovePersonalInformation = $true
    $file = Join-Path $Out 'equations.xlsx'
    if (Test-Path $file) { Remove-Item $file }
    $wb.SaveAs($file, 51)
    "wrote $file"
} finally { Stop-OwnExcel $x }
