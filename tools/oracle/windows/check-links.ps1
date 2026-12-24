# Opens the workbooks with links zcel wrote (`write_links_for_excel` in
# crates/zcel_io/tests/links.rs) in Excel, prints what it shows, then
# changes the sources, has Excel update the links, and prints that.
# Usage: check-links.ps1 -Dir folder
param([Parameter(Mandatory)] [string] $Dir)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 180
function Show($wb, [string] $what) {
    "== $($wb.Name) $what"
    $s = $wb.Worksheets.Item(1)
    foreach ($c in $s.UsedRange.Cells) {
        if ($c.HasFormula) { "$($c.Address($false, $false)) | $($c.Formula2) | $($c.Text)" }
    }
    foreach ($link in @($wb.LinkSources(1))) { "link $link status $($wb.LinkInfo($link, 3, 1))" }
}
try {
    $x.DisplayAlerts = $false
    foreach ($f in 'made.xlsx', 'worked.xlsx') {
        $wb = $x.Workbooks.Open("$Dir\$f", 0)
        Show $wb 'as opened'
        $wb.Close($false)
    }
    foreach ($f in "$Dir\Source.xlsx", "$Dir\sub dir\Far #1.xlsx", "$Dir\Changed.xlsx") {
        $src = $x.Workbooks.Open($f, 0)
        $src.Worksheets.Item(1).Range('A1').Value2 = 100
        $src.Close($true)
    }
    foreach ($f in 'made.xlsx', 'worked.xlsx') {
        $wb = $x.Workbooks.Open("$Dir\$f", 0)
        foreach ($link in @($wb.LinkSources(1))) { $wb.UpdateLink($link, 1) }
        Show $wb 'updated by Excel'
        $wb.Close($false)
    }
} finally {
    Stop-OwnExcel $x
}
