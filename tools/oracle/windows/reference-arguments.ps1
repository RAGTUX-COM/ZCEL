# Records which arguments of which functions Excel takes only a reference
# for, into reference-arguments.txt beside the tests of the formula
# evaluator (or $Out): it refuses the formula when anything else is typed
# there. A line is a function and the numbers of those arguments, of the
# first six; then, after `---`, the functions whose results Excel takes
# in such a place (tried in ROW).
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\src\formula\reference-arguments.txt")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 500
$lines = [Collections.Generic.List[string]]::new()
$makes = [Collections.Generic.List[string]]::new()
try {
    $b = $x.Workbooks.Add()
    $c = $b.Worksheets.Item(1).Range('P1')
    function Takes($formula) { try { $c.Formula2 = $formula; [void] $c.ClearContents(); $true } catch { $false } }
    foreach ($line in [IO.File]::ReadAllLines("$PSScriptRoot\..\..\..\docs\functions.md")) {
        if ($line -notmatch '^\| `([A-Z0-9_.]+)` \| ([^|]*) \|') { continue }
        $name = $Matches[1]
        $most = [Math]::Min(6, @($Matches[2] -split ',' | Where-Object { $_.Trim() }).Count + $(if ($Matches[2] -match '\.\.\.|…') { 1 } else { 0 }))
        $only = @()
        $taken = $false
        for ($n = 1; $n -le $most; $n++) {
            $given = @('$G$1:$G$2') * $n
            if (-not (Takes "=$name($($given -join ','))")) { continue }
            if (-not $taken) { $taken = $true; if (Takes "=ROW($name($($given -join ',')))") { $makes.Add($name) } }
            for ($i = 0; $i -lt $n; $i++) {
                if ($only -contains ($i + 1)) { continue }
                $with = $given.Clone(); $with[$i] = '{1}'
                if (-not (Takes "=$name($($with -join ','))")) { $only += $i + 1 }
            }
        }
        if ($only) { $lines.Add("$name $(($only | Sort-Object) -join ' ')") }
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllText($Out, (($lines + '---' + $makes) -join "`n") + "`n")
