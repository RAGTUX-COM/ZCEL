# Has Excel for Windows make the Insert and Delete Cells fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#   insert-cells-src.xlsx    a sheet of numbers with formulas, names,
#                            conditional formats, validation, editable
#                            ranges, merged cells and two tables reading or
#                            lying over the cells B6:C7, and formulas on a
#                            second sheet reading them
#   insert-cells-down.xlsx   the same after Insert Cells, Shift Down on B6:C7
#   insert-cells-right.xlsx  ... Insert Cells, Shift Right
#   insert-cells-up.xlsx     ... Delete Cells, Shift Up
#   insert-cells-left.xlsx   ... Delete Cells, Shift Left
#   insert-cells-table-src.xlsx  two tables, one over B4:C9 and one over
#                            E4:G7, with numbers around them
#   insert-cells-table-up.xlsx    after Delete Cells, Shift Up on B6:B7,
#                            which Excel widens to the table's columns
#   insert-cells-table-left.xlsx  after Delete Cells, Shift Left on F5:F6,
#                            which Excel widens to the table's rows
#   insert-cells-table-right.xlsx after Insert Cells, Shift Right on F4:F7,
#                            which adds two columns to the table
# Scrub them with scrub.py before committing. PowerShell 7 and a desktop
# Excel; Range.Insert and Range.Delete are what the Insert and Delete
# dialogs run.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}
$xlShiftDown = -4121; $xlShiftToRight = -4161; $xlShiftUp = -4162; $xlShiftToLeft = -4159

# Row * 100 + column in A1:H11, so where each number lands says where it
# came from.
function Numbers($d, [int] $rows, [int] $cols) {
    for ($r = 1; $r -le $rows; $r++) {
        for ($c = 1; $c -le $cols; $c++) { $d.Cells($r, $c).Formula = [string]($r * 100 + $c) }
    }
}

function Source {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 2) { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
    $d = $wb.Sheets(1); $d.Name = 'Data'
    $f = $wb.Sheets(2); $f.Name = 'F'
    Numbers $d 11 8
    # Formulas among the moving cells, and one beside them.
    $d.Range('C10').Formula = '=C6+C8'
    $d.Range('E6').Formula = '=B6+D7'
    $d.Range('H3').Formula = '=SUM(C3:C10)'
    # Merged cells that move: one in the columns B:C, one in the rows 6:7.
    $d.Range('B11:C11').Merge()
    $d.Range('G6:G7').Merge()
    # Tables: one under the cells in B:C, one beside them in 6:7.
    foreach ($k in @{ B13 = 'Code'; C13 = 'Size'; B14 = 'k'; C14 = '1'; B15 = 'm'; C15 = '2';
            J6 = 'J'; K6 = 'K'; J7 = '7'; K7 = '8' }.GetEnumerator()) {
        $d.Range($k.Key).Formula = $k.Value
    }
    $t = $d.ListObjects.Add(1, $d.Range('B13:C15'), [Type]::Missing, 1); $t.Name = 'T'
    $u = $d.ListObjects.Add(1, $d.Range('J6:K7'), [Type]::Missing, 1); $u.Name = 'U'
    $names = [ordered]@{
        Cell = '=Data!$C$6'; Below = '=Data!$C$9'; Span = '=Data!$C$3:$C$10'; Gone = '=Data!$B$6:$C$7'
        Part = '=Data!$C$5:$C$6'; Sixth = '=Data!$A$6:$H$6'; Right = '=Data!$E$6'; Across = '=Data!$B$6:$H$6'
        Whole = '=Data!$C:$C'; Mixed = '=Data!$C$7:$C$9'; Wide = '=Data!$B$5:$D$5'
    }
    foreach ($n in $names.Keys) { $wb.Names.Add($n, $names[$n]) | Out-Null }
    $formulas = @(
        '=Data!C6', '=Data!C8', '=SUM(Data!C3:C10)', '=SUM(Data!C6:C7)', '=SUM(Data!C5:C6)',
        '=SUM(Data!B6:D6)', '=SUM(Data!C7:C9)', '=Data!E6', '=SUM(Data!A6:H6)', '=SUM(Data!D6:F7)',
        '=Data!$C$9', '=SUM(Data!C:C)', '=Data!C20', '=SUM(Data!C10:C30)', '=SUM(Data!B6:C7)',
        '=SUM(Data!B6:H7)', '=SUM(Data!B4:C9)', '=Data!H6', '=SUM(Data!D6:H6)', '=SUM(Data!C2:C6)',
        '=SUM(T[Size])', '=Cell', '=SUM(Span)', '=SUM(Data!6:6)', '=SUM(Data!F6:M6)',
        '=SUM(Data!A5:D8)', '=Data!B7', '=SUM(Data!B5:B8)', '=SUM(Data!C10:C21)', '=COUNT(U[K])'
    )
    for ($i = 0; $i -lt $formulas.Count; $i++) { $f.Cells($i + 1, 1).Formula = $formulas[$i] }
    # Conditional formats: across the cells, on them, beside them, below.
    $cf = $d.Range('C3:C10').FormatConditions.Add(1, 5, '=500'); $cf.Interior.Color = 255
    $cf = $d.Range('B6:C6').FormatConditions.Add(2, 0, '=B6>0'); $cf.Interior.Color = 65280
    $cf = $d.Range('A6:E6').FormatConditions.Add(2, 0, '=A6>C$3'); $cf.Font.Bold = $true
    $cf = $d.Range('D6:E7').FormatConditions.Add(2, 0, '=$B6>0'); $cf.Font.Italic = $true
    $cf = $d.Range('B8:C9').FormatConditions.Add(2, 0, '=B8>B7'); $cf.Interior.Color = 16711680
    $cf = $d.Range('C2,C8').FormatConditions.Add(2, 0, '=C2>0'); $cf.Font.Color = 255
    $cf = $d.Range('B6:C7').FormatConditions.Add(2, 0, '=B6=1'); $cf.Font.Color = 65280
    $cf = $d.Range('F6:H7').FormatConditions.Add(2, 0, '=F6>E6'); $cf.Font.Underline = 2
    # Validation, none overlapping: across the cells, beside, below.
    $d.Range('C2:C10').Validation.Add(1, 1, 1, '0', '99999') | Out-Null
    $d.Range('A7:B7').Validation.Add(2, 1, 5, '0') | Out-Null
    $d.Range('B5:B6').Validation.Add(3, 1, 1, '1,2,3') | Out-Null
    $d.Range('D6:D7').Validation.Add(6, 1, 1, '0', '9') | Out-Null
    $d.Range('B8:B9').Validation.Add(7, 1, 1, '=B8>B7') | Out-Null
    $d.Range('E4:E9').Validation.Add(7, 1, 1, '=E4>$C$9') | Out-Null
    $d.Range('G2:G3').Validation.Add(1, 1, 5, '0') | Out-Null
    # Editable ranges, as Allow Edit Ranges keeps them.
    $p = $d.Protection.AllowEditRanges
    $p.Add('Across', $d.Range('C3:C10')) | Out-Null
    $p.Add('Row', $d.Range('A6:E6')) | Out-Null
    $p.Add('Under', $d.Range('B9:C9')) | Out-Null
    $p.Add('Side', $d.Range('F6:F7')) | Out-Null
    $wb, $d
}

$wb, $d = Source
$wb.SaveAs("$Out\insert-cells-src.xlsx", 51)
$wb.Close($false)
foreach ($op in @(
        @('down', { param($r) $r.Insert($xlShiftDown) | Out-Null }),
        @('right', { param($r) $r.Insert($xlShiftToRight) | Out-Null }),
        @('up', { param($r) $r.Delete($xlShiftUp) | Out-Null }),
        @('left', { param($r) $r.Delete($xlShiftToLeft) | Out-Null }))) {
    $wb, $d = Source
    & $op[1] $d.Range('B6:C7')
    $wb.SaveAs("$Out\insert-cells-$($op[0]).xlsx", 51)
    $wb.Close($false)
}
"insert-cells-src.xlsx, insert-cells-down.xlsx, insert-cells-right.xlsx, insert-cells-up.xlsx, insert-cells-left.xlsx"

# ---- Cells deleted and inserted inside tables ---------------------------
function TableSource {
    $wb = $x.Workbooks.Add()
    $d = $wb.Sheets(1); $d.Name = 'Data'
    Numbers $d 11 8
    foreach ($k in @{ B4 = 'Name'; C4 = 'Qty'; E4 = 'P'; F4 = 'Q'; G4 = 'R' }.GetEnumerator()) {
        $d.Range($k.Key).Formula = $k.Value
    }
    $t = $d.ListObjects.Add(1, $d.Range('B4:C9'), [Type]::Missing, 1); $t.Name = 'T'
    $w = $d.ListObjects.Add(1, $d.Range('E4:G7'), [Type]::Missing, 1); $w.Name = 'W'
    $d.Range('J1').Formula = '=SUM(T[Qty])'
    $d.Range('J2').Formula = '=SUM(W[R])'
    $d.Range('J3').Formula = '=SUM(C5:C11)'
    $d.Range('J4').Formula = '=SUM(E6:H6)'
    $wb, $d
}
$wb, $d = TableSource
$wb.SaveAs("$Out\insert-cells-table-src.xlsx", 51)
$wb.Close($false)
foreach ($op in @(
        @('up', 'B6:B7', { param($r) $r.Delete($xlShiftUp) | Out-Null }),
        @('left', 'F5:F6', { param($r) $r.Delete($xlShiftToLeft) | Out-Null }),
        @('right', 'F4:F7', { param($r) $r.Insert($xlShiftToRight) | Out-Null }))) {
    $wb, $d = TableSource
    & $op[2] $d.Range($op[1])
    $wb.SaveAs("$Out\insert-cells-table-$($op[0]).xlsx", 51)
    $wb.Close($false)
}
"insert-cells-table-src.xlsx, insert-cells-table-up.xlsx, insert-cells-table-left.xlsx, insert-cells-table-right.xlsx"
$x.Quit()
