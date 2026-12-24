# Makes excel-oracle/statistics-src.xlsx: one sheet for each kind of thing
# Workbook Statistics counts that the other fixtures lack (shapes, form
# controls, groups, charts beside pictures, cells only formatted, spilled
# and data table cells). workbook-statistics.ps1 reads what Excel counts.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle\statistics-src.xlsx")
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 180
try {
    $b = $x.Workbooks.Add()
    $s = $b.Worksheets(1); $s.Name = 'Shapes'
    $s.Range('B2').Value2 = 1
    [void] $s.Shapes.AddShape(1, 100, 50, 60, 40)
    [void] $s.Shapes.AddTextbox(1, 200, 50, 60, 40)
    [void] $s.Shapes.AddLine(10, 200, 80, 220)
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Controls'
    $s.Range('A1').Value2 = 'x'
    [void] $s.Shapes.AddFormControl(0, 100, 50, 60, 20)
    [void] $s.Shapes.AddFormControl(1, 100, 90, 60, 20)
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Group'
    $one = $s.Shapes.AddShape(1, 100, 50, 60, 40); $two = $s.Shapes.AddShape(9, 180, 50, 60, 40)
    [void] $s.Shapes.Range(@($one.Name, $two.Name)).Group()
    [void] $s.Shapes.AddShape(1, 100, 150, 60, 40)
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Charts'
    1..4 | ForEach-Object { $s.Cells($_, 1).Value2 = $_ }
    [void] $s.Shapes.AddChart2(201, 51, 100, 20, 200, 120)
    [void] $s.Shapes.AddChart2(227, 4, 100, 160, 200, 120)
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Formatted'
    $s.Range('A1').Value2 = 1
    $s.Range('D9').Interior.Color = 255
    $s.Range('F3').Font.Bold = $true
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Height'
    $s.Range('A1').Value2 = 1
    $s.Rows(12).RowHeight = 40
    $s.Columns(5).ColumnWidth = 30
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Spill'
    $s.Range('A1').Formula2 = '=SEQUENCE(4)'
    $s.Range('C1:C3').FormulaArray = '=ROW(11:13)'
    $s.Range('E1').Formula = '=""'
    $s.Range('G2').Value2 = 5
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'What if'
    $s.Range('A1').Value2 = 2
    $s.Range('B2').Formula = '=A1*2'
    1..3 | ForEach-Object { $s.Cells($_ + 2, 1).Value2 = $_ }
    [void] $s.Range('A2:B5').Table([Type]::Missing, $s.Range('A1'))
    $s = $b.Worksheets.Add([Type]::Missing, $b.Sheets($b.Sheets.Count)); $s.Name = 'Column style'
    $s.Range('A1').Value2 = 1
    $s.Columns(4).Font.Bold = $true
    $s.Rows(7).Font.Bold = $true
    $b.Worksheets(1).Activate()
    $b.RemovePersonalInformation = $true
    $b.SaveAs($Out, 51)
} finally { Stop-OwnExcel $x }
