# Has Excel for Windows make views.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out) from
# views-src.xlsx there: three sheets, the first with twelve rows of data
# and print settings of every kind (which are set in the source file
# because PageSetup needs a printer that answers). Excel then sets how
# the sheets are viewed and keeps custom views of it:
#   Plain       as the source is
#   All         One: rows 3:4 and columns D:E hidden, 70%, no gridlines,
#               no zeros, B2:C5 selected; Two it: formulas shown, no
#               headings, 150%, frozen at C13 with row 11 at the top;
#               Three hidden; Two it in front
#   PrintOnly   the same with the print settings only
#   HiddenOnly  the same with the hidden rows, columns and filter only
#   Neither     the same with neither
#   Filt        One in front and filtered to n > 6
# views.txt beside it (in $Report, if given) lists what showing each view
# in turn sets. Scrub views.xlsx with scrub.py before committing.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Report = ''
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$lines = New-Object System.Collections.Generic.List[string]
$x = Start-OwnExcel -Seconds 300
try {
    $x.Visible = $true
    $b = $x.Workbooks.Open("$Out\views-src.xlsx")
    $one = $b.Worksheets('One'); $two = $b.Worksheets('Two it'); $three = $b.Worksheets('Three')
    $w = $x.ActiveWindow
    function Report-State([string] $label) {
        $front = $b.ActiveSheet.Name
        $lines.Add("$label`tfront $front`tThree $($three.Visible)")
        foreach ($s in $one, $two) {
            $s.Activate()
            $rows = (1..14 | Where-Object { $s.Rows($_).Hidden }) -join ','
            $cols = (1..14 | Where-Object { $s.Columns($_).Hidden }) -join ','
            $lines.Add("  $($s.Name)`tzoom $($w.Zoom)`tgridlines $($w.DisplayGridlines)`theadings $($w.DisplayHeadings)`tzeros $($w.DisplayZeros)`tformulas $($w.DisplayFormulas)`tselection $($x.Selection.Address())`tfrozen $($w.SplitRow),$($w.SplitColumn)`thidden rows $rows`thidden columns $cols`tfilter $($s.FilterMode)")
        }
        $b.Worksheets($front).Activate()
    }
    [void] $b.CustomViews.Add('Plain', $true, $true)
    $one.Rows('3:4').Hidden = $true
    $one.Columns('D:E').Hidden = $true
    $w.Zoom = 70; $w.DisplayGridlines = $false; $w.DisplayZeros = $false
    [void] $one.Range('B2:C5').Select()
    $two.Activate()
    $w.DisplayFormulas = $true; $w.DisplayHeadings = $false; $w.ScrollRow = 11
    [void] $two.Range('C13').Select()
    $w.FreezePanes = $true
    $two.Columns(3).ColumnWidth = 20
    $w.Zoom = 150
    $three.Visible = 0
    [void] $b.CustomViews.Add('All', $true, $true)
    [void] $b.CustomViews.Add('PrintOnly', $true, $false)
    [void] $b.CustomViews.Add('HiddenOnly', $false, $true)
    [void] $b.CustomViews.Add('Neither', $false, $false)
    $one.Activate()
    [void] $one.Range('A1:B12').AutoFilter(1, '>6')
    [void] $b.CustomViews.Add('Filt', $true, $true)
    $b.SaveAs("$Out\views.xlsx", 51)
    foreach ($n in 'Plain', 'All', 'Filt', 'PrintOnly', 'HiddenOnly', 'Neither', 'Plain', 'Neither', 'PrintOnly', 'HiddenOnly') {
        $b.CustomViews.Item($n).Show()
        Report-State $n
    }
    if ($Report) { Set-Content -LiteralPath "$Report\views.txt" -Value $lines -Encoding utf8 }
} finally { Stop-OwnExcel $x }
