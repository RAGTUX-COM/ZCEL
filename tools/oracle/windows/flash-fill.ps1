# Records what Excel's Flash Fill (`Range.FlashFill`) makes of the columns
# of flash-fill-cases.txt, into excel.txt beside the tests of
# zcel_core/src/flash_fill.rs (or $Out). A case is `=== name`, then a line
# a row: the cells beside and the example as they show, and what the
# filled column holds afterwards (`'` before text), split by tabs; `!` after the name says Excel refused.
param(
    [string] $Cases = "$PSScriptRoot\flash-fill-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\src\flash_fill\excel.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$lines = [Collections.Generic.List[string]]::new()
$lines.Add('# Made by tools/oracle/windows/flash-fill.ps1.')
$columns = [Collections.Generic.List[object]]::new()
foreach ($line in [IO.File]::ReadAllLines($Cases)) {
    if ($line.StartsWith('#')) { continue }
    if ($line.StartsWith('=== ')) { $case = @{ name = $line.Substring(4); rows = [Collections.Generic.List[object]]::new() }; $columns.Add($case); continue }
    $cells, $example = $line -split ' => ', 2
    $case.rows.Add(@{ cells = @($cells -split '\|'); example = "$example" })
}
$x = Start-OwnExcel -Seconds 500
try {
    $b = $x.Workbooks.Add()
    foreach ($case in $columns) {
        $s = $b.Worksheets.Add()
        $width = ($case.rows | ForEach-Object { $_.cells.Count } | Measure-Object -Maximum).Maximum
        $r = 0
        foreach ($row in $case.rows) {
            $r++
            for ($c = 0; $c -lt $row.cells.Count; $c++) { if ($row.cells[$c] -ne '') { $s.Cells.Item($r, $c + 1).FormulaLocal = $row.cells[$c] } }
            if ($row.example -ne '') { $s.Cells.Item($r, $width + 1).FormulaLocal = $row.example }
        }
        [void] $s.Columns.AutoFit()
        $given = @(for ($i = 1; $i -le $r; $i++) { $s.Cells.Item($i, $width + 1).Text })
        $first = 1; while ($given[$first - 1] -eq '') { $first++ }
        $refused = ''
        try { [void] $s.Range($s.Cells.Item($first, $width + 1), $s.Cells.Item($r, $width + 1)).FlashFill() } catch { $refused = "`t!" }
        $lines.Add("=== $($case.name)$refused")
        for ($i = 1; $i -le $r; $i++) {
            $cells = @(for ($c = 1; $c -le $width; $c++) { $s.Cells.Item($i, $c).Text })
            $got = $s.Cells.Item($i, $width + 1)
            $value = $got.Value2
            $kind = if ($value -is [string]) { "'" } else { '' }
            $lines.Add((($cells + $given[$i - 1] + "$kind$($got.Formula)") -join "`t"))
        }
        [void] $s.Delete()
    }
} finally { Stop-OwnExcel $x }
[void] [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Out))
[IO.File]::WriteAllText($Out, ($lines -join "`n") + "`n")
