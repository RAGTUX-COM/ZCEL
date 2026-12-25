# Opens the workbook zcel wrote changed pictures in and compares what Excel
# reads of each, "made [...]" by its name, with what its name asks for: every
# effect and every value of it. Then has Excel take the first effect off
# one and save, and says how large the image it made is.
#
#   ZCEL_ORACLE_DIR=<dir> cargo test -p zcel_io --test picture_adjust -- --ignored write_adjustments_for_excel
#   pwsh tools/oracle/windows/check-adjustments.ps1 <dir>\made-adjustments.xlsx
param([Parameter(Mandatory)][string] $File)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$File = [IO.Path]::GetFullPath($File)
$Kinds = @{ light = 3; sharpen = 25; saturation = 24; temperature = 7; blur = 2; cutout = 8; pencil = 20 }
$Told = @{ 'changed' = 'light 0.3 0'; 'none' = '' }
$x = Start-OwnExcel -Seconds 300
$bad = 0
try {
    # A file Excel had to repair would not open here.
    $wb = $x.Workbooks.Open($File, 0, $true)
    foreach ($p in $wb.Worksheets(1).Shapes) {
        if (-not $p.Name.StartsWith('made ')) { continue }
        $name = $p.Name.Substring(5).Trim('[]') -replace '^jpg ', ''
        if ($Told.ContainsKey($name)) { $name = $Told[$name] }
        $want = @($name -split ' \+ ' | Where-Object { $_ })
        $effects = $p.Fill.PictureEffects
        $said = foreach ($i in 1..[math]::Max(1, $effects.Count)) {
            if ($effects.Count -eq 0) { break }
            $e = $effects.Item($i); $v = @()
            for ($k = 1; $k -le $e.EffectParameters.Count; $k++) { $v += [double]$e.EffectParameters.Item($k).Value }
            [pscustomobject]@{ Type = $e.Type; Values = $v }
        }
        $said = @($said | Where-Object { $_ })
        $fits = $said.Count -eq $want.Count
        for ($i = 0; $fits -and $i -lt $want.Count; $i++) {
            $kind, $values = $want[$i] -split ' '
            if ($said[$i].Type -ne $Kinds[$kind]) { $fits = $false }
            $from = if ($kind -in 'cutout', 'pencil') { 1 } else { 0 }
            $n = $from
            foreach ($w in $values) {
                if ([math]::Abs([double]::Parse($w, [cultureinfo]::InvariantCulture) - $said[$i].Values[$n]) -gt 1e-3) { $fits = $false }
                $n++
            }
        }
        if (-not $fits) { $bad++ }
        '{0}: {1} {2}' -f $p.Name, $(if ($fits) { 'as asked' } else { 'NOT as asked' }), (($said | ForEach-Object { "$($_.Type)($($_.Values -join ' '))" }) -join ', ')
    }
    foreach ($name in 'made [sharpen 0.25 + temperature 5300 + saturation 0.66 + light 0.2 0.2]', 'made [jpg light 0.2 0]') {
        $wb.Worksheets(1).Shapes.Item($name).Fill.PictureEffects.Item(1).Delete()
    }
    $wb.SaveCopyAs((Join-Path ([IO.Path]::GetDirectoryName($File)) 'adjustments-by-excel.xlsx'))
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
"$bad not as asked"
