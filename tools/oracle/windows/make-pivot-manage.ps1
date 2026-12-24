# Has Excel for Windows move, clear and give other data to a pivot table,
# and save each state:
#
#   pwsh tools/oracle/windows/make-pivot-manage.ps1 [-Out dir]
#
#   pivot-manage-src.xlsx         the corpus's table by Region and Product
#                                 with a filter (Quarter, on Q2), North
#                                 hidden and a calculated field, and other
#                                 data at G1 of Data
#   pivot-manage-moved.xlsx       the corpus's table with that filter moved to
#                                 B5 of a new sheet
#   pivot-manage-up.xlsx          and to A1: lower, for its filter
#   pivot-manage-unfiltered.xlsx  Clear Filters
#   pivot-manage-cleared.xlsx     Clear All
#   pivot-manage-source.xlsx      reading G1:J4 instead (Change Data Source)
#   pivot-manage-hand.xlsx        the corpus's table, North and South grouped
#   pivot-manage-hand-source.xlsx reading G1:J4 instead
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `tables_are_managed_as_excel_does` in crates/zcel_io/tests/pivot_manage.rs
# does the same in zcel and compares. Scrub the files with scrub.py before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$Corpus = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus\pivot.xlsx")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"

# Excel rejects calls while it is busy (refreshing after an open); retry.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A|null-valued') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
$x = Start-OwnExcel -Seconds 400

# Opens `$from`, has `$change` change its table `$pt`, saves it as `$name`.
function State([string] $from, [string] $name, [scriptblock] $change) {
    $wb = Busy { $x.Workbooks.Open($from, 0, $true) }
    $sheet = Busy { $wb.Worksheets.Item('Pivot') }
    $pt = Busy { $sheet.PivotTables(1) }
    . $change
    Busy { $wb.SaveCopyAs("$Out\$name.xlsx") }
    Busy { $wb.Close($false) }
    "$name.xlsx"
}
function Other-Data { Busy { $pt.ChangePivotCache($wb.PivotCaches().Create(1, 'Data!R1C7:R4C10')) } }
function Put-Other {
    $data = Busy { $wb.Worksheets.Item('Data') }
    $rows = @(
        @('Region', 'Quarter', 'Amount', 'Extra'),
        @('West', 'Q3', 7, 'b'), @('South', 'Q1', 9, 'c'), @('North', 'Q1', 5, 'a'))
    for ($r = 0; $r -lt 4; $r++) {
        for ($c = 0; $c -lt 4; $c++) {
            Busy { $data.Cells.Item($r + 1, 7 + $c).Formula = "$($rows[$r][$c])" }
        }
    }
}

try {
    State $Corpus 'pivot-manage-src' {
        Put-Other
        Busy { $pt.PivotFields('Quarter').Orientation = 3 }
        Busy { $pt.PivotFields('Quarter').CurrentPage = 'Q2' }
        Busy { $pt.PivotFields('Region').PivotItems('North').Visible = $false }
        Busy { $pt.CalculatedFields().Add('Twice', '=Amount*2') } | Out-Null
        Busy { $pt.AddDataField($pt.PivotFields('Twice'), 'Sum of Twice', -4157) } | Out-Null
    }
    $src = "$Out\pivot-manage-src.xlsx"
    # Excel falls over (Excel 16, December 2026) moving the table of
    # pivot-manage-src.xlsx, so the corpus's own is moved, and then given its
    # filter and moved again.
    foreach ($to in @(@('moved', 'New!$B$5'), @('up', 'New!$A$1'))) {
        State $Corpus "pivot-manage-$($to[0])" {
            $new = Busy { $wb.Worksheets.Add() }
            Busy { $new.Name = 'New' }
            Busy { $sheet.Activate() }
            Busy { $pt.Location = 'New!$H$9' }
            $pt = Busy { $new.PivotTables(1) }
            Busy { $pt.PivotFields('Quarter').Orientation = 3 }
            Busy { $pt.Location = $to[1] }
        }
    }
    State $src 'pivot-manage-unfiltered' { Busy { $pt.ClearAllFilters() } }
    State $src 'pivot-manage-cleared' { Busy { $pt.ClearTable() } }
    State $src 'pivot-manage-source' { Other-Data }
    State $Corpus 'pivot-manage-hand' {
        Put-Other
        Busy { $sheet.Activate() }
        $labels = Busy { , $sheet.Range('A5,A9') }
        Busy { $labels.Group() } | Out-Null
    }
    State "$Out\pivot-manage-hand.xlsx" 'pivot-manage-hand-source' { Other-Data }
} finally {
    Stop-OwnExcel $x
}
