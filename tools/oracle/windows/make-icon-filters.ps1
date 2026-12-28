# Has Excel for Windows make icon-filters.xlsx and icon-filters.xlsb in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#
#   pwsh tools/oracle/windows/make-icon-filters.ps1 [-Out dir]
#
# One sheet for each AutoFilter by an icon: of Excel 2007 ("Lights") and of
# Excel 2010 ("Stars", "Triangles", "Boxes"), which files hold another way,
# and by no icon ("None"). The sheet "Shown" says which rows of each Excel
# shows. crates/zcel_io/tests/icon_filters.rs reads them. Scrub the files
# with scrub.py before committing. PowerShell 7 and a desktop Excel.
[CmdletBinding(PositionalBinding = $false)]
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
. "$PSScriptRoot\retry-busy.ps1"
$m = [Type]::Missing

function Add-Sheet($wb, [string] $name) {
    $ws = $wb.Worksheets.Add($m, $wb.Worksheets.Item($wb.Worksheets.Count))
    $ws.Name = $name
    $ws
}

# The icon set (XlIconSet) and the icon of it, counted from 1; 0 for none.
$filters = [ordered]@{
    Lights = 4, 1; Stars = 18, 1; Triangles = 19, 2; Boxes = 20, 3; None = 18, 0
}
try {
    $x.DisplayAlerts = $false
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    $first = $wb.Worksheets.Item(1)
    $shown = @()
    foreach ($name in $filters.Keys) {
        $set, $icon = $filters[$name]
        $ws = Add-Sheet $wb $name
        $ws.Range('A1').Value2 = 'Number'
        foreach ($r in 2..10) { $ws.Cells.Item($r, 1).Value2 = [double] $r }
        $ws.Range('A11').Value2 = 'text'
        $rule = $ws.Range('A2:A11').FormatConditions.AddIconSetCondition()
        $rule.IconSet = $wb.IconSets.Item($set)
        # xlFilterIcon and xlFilterNoIcon.
        if ($icon) { [void] $ws.Range('A1:A11').AutoFilter(1, $wb.IconSets.Item($set).Item($icon), 10) }
        else { [void] $ws.Range('A1:A11').AutoFilter(1, $m, 14) }
        $rows = @(2..11 | Where-Object { -not $ws.Rows.Item($_).Hidden })
        $shown += , @($name, ($rows -join ' '))
    }
    $ws = Add-Sheet $wb 'Shown'
    $ws.Range('B:B').NumberFormat = '@'
    for ($i = 0; $i -lt $shown.Count; $i++) {
        $ws.Cells.Item($i + 1, 1).Value2 = $shown[$i][0]
        $ws.Cells.Item($i + 1, 2).Value2 = $shown[$i][1]
    }
    $first.Delete()
    $wb.SaveAs("$Out\icon-filters.xlsx", 51)
    $wb.SaveAs("$Out\icon-filters.xlsb", 50)
    $wb.Close($false)
    'icon-filters.xlsx icon-filters.xlsb'
} finally {
    $wb = $ws = $first = $rule = $null
    Stop-OwnExcel $x
}
