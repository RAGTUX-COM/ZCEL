# What Excel reads of the SmartArt in workbooks: a line a diagram, with its
# sheet, name, layout, colours, style, whether it goes the other way, its
# lines with their levels, and where its shapes are, in points from its
# corner. Run it through rundesk.ps1, as Excel lays a diagram out only when
# it is shown:
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/read-smartart.ps1 -Log out.log -ScriptArgs "a.xlsx, b.xlsx"
#
# -Resave dir has Excel change a cell and save each there too. Whether it
# opens them without repair is open-check.ps1's to say.
param([Parameter(Mandatory)][string[]] $Books, [string] $Resave = '', [int] $Shapes = 3)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 900 -PrivateDesktop
try {
    Show-OwnExcel $x
    foreach ($book in $Books) {
        $wb = $x.Workbooks.Open($book, 0, -not $Resave)
        "== $([IO.Path]::GetFileName($book))"
        foreach ($s in $wb.Worksheets) {
            $s.Activate(); Start-Sleep -Milliseconds 500
            foreach ($p in $s.Shapes) {
                if (-not $p.HasSmartArt) { "$($s.Name) | $($p.Name) | no SmartArt"; continue }
                $a = $p.SmartArt
                $lines = foreach ($n in $a.AllNodes) { "$($n.Level):$($n.TextFrame2.TextRange.Text)" }
                $at = if ($Shapes) {
                    foreach ($g in @($p.GroupItems)[0..($Shapes - 1)]) {
                        if ($g) { '[{0:n1} {1:n1} {2:n1} {3:n1}]' -f ($g.Left - $p.Left), ($g.Top - $p.Top), $g.Width, $g.Height }
                    }
                }
                "$($s.Name) | $($p.Name) | $($a.Layout.Name) | $($a.Color.Name) | $($a.QuickStyle.Name) | $($a.Reverse) | $($lines -join ' / ') | $($p.GroupItems.Count): $at"
            }
        }
        if ($Resave) {
            $wb.RemovePersonalInformation = $true
            $wb.Worksheets(1).Range('Z99').Value2 = 1
            $wb.SaveAs((Join-Path $Resave ([IO.Path]::GetFileName($book))), 51)
        }
        $wb.Close($false)
    }
} finally { Stop-OwnExcel $x }
