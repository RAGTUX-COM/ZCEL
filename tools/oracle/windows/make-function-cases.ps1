# Has Excel compute the cases of one family of worksheet functions and
# writes them with its results where zcel_core's tests read them:
#
#   pwsh tools/oracle/windows/make-function-cases.ps1 -Family bessel
#   pwsh tools/oracle/windows/make-function-cases.ps1            # every family
#
# The cases are tools/oracle/windows/function-cases/<family>.txt. A block
# starts with three `=` and its name; a `C` line puts an input in a cell
# of the block's sheet as if typed (columns A to X); an `H` line gives a
# cell a horizontal alignment by its name in the file format (`fill`,
# `centerContinuous`); a `P` line makes a PivotTable (its top-left cell,
# source range, row fields, column fields, `Sum:Field` value fields and
# options: `tabular`, `outline`, `nosub`, `nogrand`, `datarows`,
# `page:Field=Item`; `-` for none); an `S` line makes another sheet of that
# name, whose cells the `C` and `H` lines after it fill; an `N` line gives
# the block's sheet a name (the name, what it refers to with its `=`);
# an `F` line is a formula without its `=`. The results go to
# crates/zcel_core/src/formula/eval/tests/oracle/<family>.txt: the same
# lines, each `F` line followed by what Excel gave, which the test
# `functions_agree_with_excel` compares with zcel.
#
# Each formula is entered alone in Z1 through Formula2 and read through
# Value2, so nothing is rounded to what a cell shows. A result is
# `n:` and a number in the shortest form that reads back to the same
# double, `s:` and text (`\t`, `\n` and `\\` escaped), `b:TRUE`,
# `e:#NUM!`, `blank`, or `!` when Excel refused the formula. A spilled
# result is `a:<rows>x<cols>` followed by each cell, row by row.
#
# The Excel is our own, hidden, and is closed by its process id, taken
# from its window handle when it is made.
param(
    [string[]] $Family,
    [string] $Cases = (Join-Path $PSScriptRoot 'function-cases'),
    [string] $Out = (Join-Path $PSScriptRoot '..\..\..\crates\zcel_core\src\formula\eval\tests\oracle')
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
if (-not $Family) {
    $Family = Get-ChildItem $Cases -Filter *.txt | ForEach-Object { $_.BaseName }
}

Add-Type -Namespace FunctionCases -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'

$errors = @{
    -2146826288 = '#NULL!'; -2146826281 = '#DIV/0!'; -2146826273 = '#VALUE!'
    -2146826265 = '#REF!'; -2146826259 = '#NAME?'; -2146826252 = '#NUM!'
    -2146826246 = '#N/A'; -2146826245 = '#GETTING_DATA'; -2146826243 = '#SPILL!'
    -2146826242 = '#CONNECT!'; -2146826241 = '#BLOCKED!'; -2146826240 = '#UNKNOWN!'
    -2146826239 = '#FIELD!'; -2146826238 = '#CALC!'
}
$inv = [Globalization.CultureInfo]::InvariantCulture

function Encode($v) {
    if ($null -eq $v) { return 'blank' }
    if ($v -is [double]) { return 'n:' + $v.ToString('R', $inv) }
    if ($v -is [bool]) { return 'b:' + $v.ToString().ToUpperInvariant() }
    if ($v -is [int]) {
        if ($errors.ContainsKey($v)) { return 'e:' + $errors[$v] }
        return "e:?$v"
    }
    if ($v -is [string]) {
        return 's:' + $v.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n')
    }
    # Currency and dates come through Value2 as doubles; anything else is
    # written as its type so the case can be looked at.
    return "?:$($v.GetType().Name):$v"
}

$x = New-Object -ComObject Excel.Application
$x.Visible = $false
$x.DisplayAlerts = $false
$ExcelPid = [uint32]0
[FunctionCases.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
try {
    $wb = $x.Workbooks.Add()
    foreach ($name in $Family) {
        $source = Join-Path $Cases "$name.txt"
        $lines = Get-Content $source -Encoding utf8
        $result = [Collections.Generic.List[string]]::new()
        $ws = $cells = $null
        $others = @()
        $count = 0
        foreach ($line in $lines) {
            if ($line.StartsWith('=== ')) {
                # The other sheets of the block before, whose names this
                # one may give its own.
                foreach ($other in $others) { [void]$other.Delete() }
                $others = @()
                $ws = $cells = $wb.Worksheets.Add()
                $result.Add($line)
                continue
            }
            $parts = $line -split "`t"
            if ($parts[0] -eq 'C' -and $parts.Count -ge 3) {
                # Formula2, not Value2: it reads the text as typing does.
                $cells.Range($parts[1]).Formula2 = $parts[2]
                $result.Add($line)
            } elseif ($parts[0] -eq 'H' -and $parts.Count -ge 3) {
                # A cell's horizontal alignment, by its name in the file format.
                $alignments = @{
                    general = 1; left = -4131; center = -4108; right = -4152; fill = 5
                    justify = -4130; centerContinuous = 7; distributed = -4117
                }
                $cells.Range($parts[1]).HorizontalAlignment = $alignments[$parts[2]]
                $result.Add($line)
            } elseif ($parts[0] -eq 'P' -and $parts.Count -ge 7) {
                # A PivotTable: where, source, row fields, column fields,
                # value fields (function:field) and options.
                $cache = $wb.PivotCaches().Create(1, $ws.Range($parts[2]))
                $pt = $cache.CreatePivotTable($ws.Range($parts[1]), "PivotTable$($count + $result.Count)")
                $options = $parts[6] -split ','
                foreach ($f in ($parts[3] -split ',')) { if ($f -ne '-') { $pt.PivotFields($f).Orientation = 1 } }
                foreach ($f in ($parts[4] -split ',')) { if ($f -ne '-') { $pt.PivotFields($f).Orientation = 2 } }
                $functions = @{ Sum = -4157; Count = -4112; Average = -4106; Max = -4136; Min = -4139 }
                foreach ($d in ($parts[5] -split ',')) {
                    $fn, $f = $d -split ':'
                    [void]$pt.AddDataField($pt.PivotFields($f), "$fn of $f", $functions[$fn])
                }
                if ($options -contains 'tabular') { $pt.RowAxisLayout(1) }
                if ($options -contains 'outline') { $pt.RowAxisLayout(2) }
                if ($options -contains 'nosub') {
                    foreach ($f in (($parts[3] -split ',') + ($parts[4] -split ','))) {
                        if ($f -ne '-') { $pt.PivotFields($f).Subtotals(1) = $false }
                    }
                }
                if ($options -contains 'nogrand') { $pt.RowGrand = $false; $pt.ColumnGrand = $false }
                if ($options -contains 'datarows') { $pt.DataPivotField.Orientation = 1 }
                foreach ($o in $options) {
                    # page:Field filters by a field, page:Field=Item to one item.
                    if ($o -like 'page:*') {
                        $f, $item = $o.Substring(5) -split '=', 2
                        $pt.PivotFields($f).Orientation = 3
                        if ($item) { $pt.PivotFields($f).CurrentPage = $item }
                    }
                }
                $result.Add($line)
            } elseif ($parts[0] -eq 'S' -and $parts.Count -ge 2) {
                $cells = $wb.Worksheets.Add([Type]::Missing, $ws)
                $cells.Name = $parts[1]
                $others += $cells
                $result.Add($line)
            } elseif ($parts[0] -eq 'N' -and $parts.Count -ge 3) {
                $ws.Activate()
                [void]$ws.Names.Add($parts[1], $parts[2])
                $result.Add($line)
            } elseif ($parts[0] -eq 'F' -and $parts.Count -ge 2) {
                $cell = $ws.Range('Z1')
                $shown = '!'
                try {
                    $cell.Formula2 = '=' + $parts[1]
                    if ($cell.HasSpill) {
                        $area = $cell.SpillingToRange
                        $rows = $area.Rows.Count
                        $cols = $area.Columns.Count
                        $values = $area.Value2
                        $cellsOut = for ($r = 1; $r -le $rows; $r++) {
                            for ($c = 1; $c -le $cols; $c++) { Encode $values[$r, $c] }
                        }
                        $shown = "a:${rows}x${cols}`t" + ($cellsOut -join "`t")
                    } else {
                        $shown = Encode $cell.Value2
                    }
                } catch {
                    $shown = '!'
                }
                $cell.ClearContents() | Out-Null
                $result.Add("F`t$($parts[1])`t$shown")
                $count++
            } else {
                $result.Add($line)
            }
        }
        $target = Join-Path $Out "$name.txt"
        [IO.File]::WriteAllText($target, (($result -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
        "wrote $count cases to $target"
    }
    $wb.Close($false)
} finally {
    try { $x.Quit() } catch {}
    Start-Sleep -Milliseconds 500
    if ($ExcelPid -ne 0) {
        Stop-Process -Id $ExcelPid -Force -ErrorAction SilentlyContinue
    }
}
