# Has Excel for Windows save two workbooks as .xlsx and .xlsb into
# crates/zcel_io/tests/fixtures/xlsb (or $Out), so that a test can compare
# what zcel holds of the one and the other:
#   sorts      sheets, a filter and a table that remember how they were
#              sorted: by values, a list, colours and icons, down and across
#   scenarios  a sheet with scenarios, and one compared without results
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\xlsb")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$missing = [Type]::Missing

function Save-Both($w, [string] $name) {
    $w.RemovePersonalInformation = $true
    $w.CheckCompatibility = $false
    $w.SaveAs("$Out\$name.xlsx", 51)
    $w.SaveAs("$Out\$name.xlsb", 50)
    $w.Close($false)
    "$name"
}

# A sheet with a small list, two of its cells coloured.
function Add-List($w, [string] $name) {
    $s = $w.Sheets.Add($missing, $w.Sheets($w.Sheets.Count))
    $s.Name = $name
    $rows = @('Name', 'Size', 'Rate'), @('b', 'Low', 3), @('a', 'High', 1), @('C', 'Medium', 2),
        @('c', 'Low', 5), @('d', 'High', 4)
    for ($r = 0; $r -lt 6; $r++) {
        for ($c = 0; $c -lt 3; $c++) {
            $value = $rows[$r][$c]
            if ($value -is [string]) { $s.Cells($r + 1, $c + 1).Value2 = [string] $value }
            else { $s.Cells($r + 1, $c + 1).Value2 = [double] $value }
        }
    }
    $s.Range('A3').Interior.Color = 255
    $s.Range('A5').Font.Color = 16711680
    $s
}

# Sorts the list of $s by the keys made already.
function Invoke-Sort($s, [int] $header = 1) {
    $s.Sort.SetRange($s.Range('A1:C6'))
    $s.Sort.Header = $header
    $s.Sort.Apply()
}

$x = Start-OwnExcel -Seconds 600
try {
    $x.AutomationSecurity = 3
    $w = $x.Workbooks.Add()
    $s = Add-List $w 'By a list'
    [void] $s.Sort.SortFields.Add($s.Range('B2:B6'), 0, 1, 'High,Medium,Low')
    [void] $s.Sort.SortFields.Add($s.Range('A2:A6'), 0, 2)
    $s.Sort.MatchCase = $true
    $s.Sort.SortMethod = 2
    Invoke-Sort $s
    $s = Add-List $w 'Across'
    [void] $s.Sort.SortFields.Add($s.Range('A2:C2'), 0, 1)
    $s.Sort.Orientation = 2
    Invoke-Sort $s 2
    $s = Add-List $w 'Colors'
    $key = $s.Sort.SortFields.Add($s.Range('A2:A6'), 1, 1)
    $key.SortOnValue.Color = 255
    $key = $s.Sort.SortFields.Add($s.Range('A2:A6'), 2, 2)
    $key.SortOnValue.Color = 16711680
    Invoke-Sort $s
    $s = Add-List $w 'Filter'
    [void] $s.Range('A1:C6').AutoFilter(2, 'High')
    $sort = $s.AutoFilter.Sort
    [void] $sort.SortFields.Add($s.Range('C2:C6'), 0, 2)
    $sort.Header = 1
    $sort.Apply()
    $s = Add-List $w 'Table'
    $sort = $s.ListObjects.Add(1, $s.Range('A1:C6'), $missing, 1).Sort
    [void] $sort.SortFields.Add($s.Range('C2:C6'), 0, 1)
    $sort.Header = 1
    $sort.Apply()
    # Sets of icons: one of Excel 2007, one of Excel 2010 and no icon.
    foreach ($set in @('Lights', 4, 3), @('Stars', 18, 1), @('None', 4, 0)) {
        $s = Add-List $w $set[0]
        $icons = $w.IconSets($set[1])
        $s.Range('C2:C6').FormatConditions.AddIconSetCondition().IconSet = $icons
        $key = $s.Sort.SortFields.Add($s.Range('C2:C6'), 3, 1)
        if ($set[2]) { $key.SetIcon($icons.Item($set[2])) }
        Invoke-Sort $s
    }
    Save-Both $w 'sorts'

    $w = $x.Workbooks.Add()
    $s = $w.Sheets(1)
    $s.Name = 'What if'
    $s.Range('A1').Value2 = 1
    $s.Range('A2').Value2 = 2
    $s.Range('B1').Formula = '=A1+A2'
    [void] $s.Scenarios().Add('Best', $s.Range('A1:A2'), @(5, 0.25), 'All <goes> well', $true, $false)
    [void] $s.Scenarios().Add('Worst', $s.Range('A1'), @(-1), '', $false, $true)
    [void] $s.Scenarios().Add('Text', $s.Range('A2,C4'), @('abc', '3 & 4'), "two`nlines", $true, $true)
    [void] $s.Scenarios('Worst').Show()
    [void] $s.Scenarios().CreateSummary(1, $s.Range('B1'))
    $s = $w.Sheets.Add()
    $s.Name = 'No results'
    [void] $s.Scenarios().Add('Date', $s.Range('A1:A2'), @('1/2/2024', '50%'), '', $true, $false)
    Save-Both $w 'scenarios'
} finally { Stop-OwnExcel $x }
