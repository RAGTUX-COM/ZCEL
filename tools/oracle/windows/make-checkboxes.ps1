# Has Excel for Windows make checkboxes.xlsx, checkbox cells over every
# kind of content and in the formats that may change where the box is or
# how it looks, and print it to checkboxes.pdf, which zcel's boxes are
# measured against (crates/zcel_core/src/checkbox.rs).
#
#   pwsh tools/oracle/windows/make-checkboxes.ps1 [-Out dir]
param([string] $Out = "$env:TEMP\oracle")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$dir = (New-Item -ItemType Directory -Force $Out).FullName
$left, $right, $center = -4131, -4152, -4108
$x = Start-OwnExcel -Seconds 120
try {
    Start-Sleep 3
    $wb = $x.Workbooks.Add()
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    $s = $wb.Sheets.Item(1)
    # On, off and empty in columns A to C, a format in each row.
    $s.Range('A1:A12').Value2 = $true
    $s.Range('B1:B12').Value2 = $false
    $s.Range('A1:D12').CellControl.SetCheckbox()
    [void] $s.Range('C1:C12').ClearContents()
    $s.Range('A2:C2').HorizontalAlignment = $left
    $s.Range('A3:C3').HorizontalAlignment = $right
    $s.Range('A4:C4').HorizontalAlignment = $center
    $s.Range('A5:C5').Font.Size = 8
    $s.Range('A6:C6').Font.Size = 20
    $s.Range('A7:C7').Font.Color = 255
    $s.Range('A8:C8').Interior.Color = 65535
    $s.Rows.Item(9).RowHeight = 40
    $s.Range('A9').VerticalAlignment = -4160
    $s.Range('B9').VerticalAlignment = $center
    $s.Range('A10:C10').HorizontalAlignment = $left
    $s.Range('A10:C10').IndentLevel = 2
    $s.Rows.Item(11).RowHeight = 9
    $s.Range('A12').ShrinkToFit = $true
    # Other contents in checkbox cells.
    $s.Range('D1').Formula = '=1=1'
    $s.Range('D2').Formula = '=1=2'
    $s.Range('D3').Value2 = 'word'
    $s.Range('D4').Value2 = 5
    $s.Range('D5').Formula = '=""'
    $s.Range('D6').Formula = '=NA()'
    $s.PageSetup.PrintGridlines = $true
    $x.DisplayAlerts = $false
    $wb.SaveAs("$dir\checkboxes.xlsx", 51)
    $wb.ExportAsFixedFormat(0, "$dir\checkboxes.pdf")
    $wb.Close($false)
    "$dir\checkboxes.xlsx and checkboxes.pdf"
} finally { Stop-OwnExcel $x }
