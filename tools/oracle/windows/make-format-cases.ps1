# Has Excel show values under number format codes and writes what it
# showed where zcel_core's tests read it:
#
#   pwsh tools/oracle/windows/make-format-cases.ps1 -Family dbnum
#   pwsh tools/oracle/windows/make-format-cases.ps1            # every family
#
# The cases are tools/oracle/windows/format-cases/<family>.txt. A block
# starts with three `=` and its name; a `V` line gives the block's values,
# separated by tabs (numbers, or `s:` and a text); an `N` line is a format
# code. The results go to crates/zcel_core/src/format/oracle/<family>.txt:
# the same lines, each `N` line with the code Excel kept for it after a
# tab (`!` when Excel refused the code) and followed by an `R` line for
# each value: the value, what the cell shows (Range.Text, the column wide
# enough for it) and what TEXT(value, code) gives (`=` when it is what
# the cell shows, else `s:` and the text, or `e:` and the error; `!`
# when Excel refused the formula). The tests of
# crates/zcel_core/src/format/oracle_tests.rs compare them with zcel.
#
# The Excel is our own, hidden, and is closed by its process id, taken
# from its window handle when it is made; a watchdog ends it if the script
# is stopped before it does.
param(
    [string[]] $Family,
    [string] $Cases = (Join-Path $PSScriptRoot 'format-cases'),
    [string] $Out = (Join-Path $PSScriptRoot '..\..\..\crates\zcel_core\src\format\oracle'),
    [string] $PidFile,
    [int] $Seconds = 1500
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'own-excel.ps1')
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
if (-not $Family) {
    $Family = Get-ChildItem $Cases -Filter *.txt | ForEach-Object { $_.BaseName }
}
$inv = [Globalization.CultureInfo]::InvariantCulture
$errors = @{
    -2146826288 = '#NULL!'; -2146826281 = '#DIV/0!'; -2146826273 = '#VALUE!'
    -2146826265 = '#REF!'; -2146826259 = '#NAME?'; -2146826252 = '#NUM!'
    -2146826246 = '#N/A'
}
function Escape([string] $s) {
    $s.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n')
}

$x = Start-OwnExcel -Seconds $Seconds
if ($PidFile) { Set-Content $PidFile $OwnExcelPid }
try {
    $wb = $x.Workbooks.Add()
    $ws = $wb.Worksheets.Item(1)
    $ws.Columns.Item(1).ColumnWidth = 120
    foreach ($name in $Family) {
        $lines = Get-Content (Join-Path $Cases "$name.txt") -Encoding utf8
        $result = [Collections.Generic.List[string]]::new()
        $values = @()
        $count = 0
        foreach ($line in $lines) {
            $parts = $line -split "`t"
            if ($parts[0] -eq 'V') {
                $values = @($parts | Select-Object -Skip 1)
                $n = $values.Count
                $ws.Range('A:B').Clear() | Out-Null
                # Text goes into cells of the Text format, so that "12"
                # stays text; the values are given in one piece.
                $cells = New-Object 'object[,]' $n, 1
                for ($i = 0; $i -lt $n; $i++) {
                    if ($values[$i].StartsWith('s:')) {
                        $ws.Cells.Item($i + 1, 1).NumberFormat = '@'
                        $cells[$i, 0] = $values[$i].Substring(2)
                    } else {
                        $cells[$i, 0] = [double]::Parse($values[$i], $inv)
                    }
                }
                $ws.Range("A1:A$n").Value2 = $cells
                $result.Add($line)
            } elseif ($parts[0] -eq 'N' -and $parts.Count -ge 2) {
                $code = $parts[1]
                $n = $values.Count
                $range = $ws.Range("A1:A$n")
                $kept = '!'
                try {
                    $range.NumberFormat = $code
                    $kept = [string] $ws.Range('A1').NumberFormat
                } catch {}
                $result.Add("N`t$code`t$kept")
                $texts = $null
                try {
                    $ws.Range("B1:B$n").Formula2 = '=TEXT(A1,"' + $code.Replace('"', '""') + '")'
                    $texts = $ws.Range("B1:B$n").Value2
                } catch {}
                for ($i = 1; $i -le $n; $i++) {
                    $shown = if ($kept -eq '!') { '!' } else { Escape ([string] $ws.Cells.Item($i, 1).Text) }
                    # Number signs fill the cell when it cannot show the
                    # value: five stand for however many there were.
                    if ($shown -match '^#{6,}$') { $shown = '#####' }
                    $t = '!'
                    if ($null -ne $texts) {
                        $v = if ($n -eq 1) { $texts } else { $texts[$i, 1] }
                        if ($v -is [string]) { $t = 's:' + (Escape $v) }
                        elseif ($v -is [int] -and $errors.ContainsKey($v)) { $t = 'e:' + $errors[$v] }
                        else { $t = "?:$v" }
                    }
                    if ($t -ceq "s:$shown") { $t = '=' }
                    $result.Add("R`t$($values[$i - 1])`t$shown`t$t")
                    $count++
                }
                $ws.Range("B1:B$n").ClearContents() | Out-Null
                # A workbook holds some two hundred codes of its own, so
                # each is taken out again.
                if ($kept -ne '!') {
                    $range.NumberFormat = 'General'
                    try { $wb.DeleteNumberFormat($kept) } catch {}
                    for ($i = 0; $i -lt $n; $i++) {
                        if ($values[$i].StartsWith('s:')) { $ws.Cells.Item($i + 1, 1).NumberFormat = '@' }
                    }
                }
            } else {
                $result.Add($line)
            }
        }
        $target = Join-Path $Out "$name.txt"
        [IO.File]::WriteAllText($target, (($result -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
        "wrote $count cases to $target"
    }
} finally {
    Stop-OwnExcel $x
}
