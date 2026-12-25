# Prints what Excel shows for the spill at A1 of each named sheet of a book.
param([string] $Book, [string[]] $Sheets)
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
try {
    $wb = $x.Workbooks.Open($Book, 0, $true)
    $x.CalculateFull()
    foreach ($name in $Sheets) {
        $ws = $wb.Worksheets.Item($name)
        $a1 = $ws.Range('A1')
        $f = $a1.Formula2
        $spill = $null
        try { if ($a1.HasSpill) { $spill = $a1.SpillingToRange } } catch {}
        if (-not $spill) { "$name  $f`n    (no spill) text=[$($a1.Text)]"; continue }
        "$name  $f  -> $($spill.Address($false, $false))"
        $rows = $spill.Rows.Count; $cols = $spill.Columns.Count
        for ($r = 1; $r -le $rows; $r++) {
            $line = for ($c = 1; $c -le $cols; $c++) {
                $cell = $spill.Item($r, $c)
                $t = $cell.Text
                $v = $cell.Value2
                if ($null -eq $v) { '<empty>' } elseif ("$t" -eq '') { "<'' $v>" } else { $t }
            }
            "    " + ($line -join ' | ')
        }
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
