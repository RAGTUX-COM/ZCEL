# Has Excel read the corpus of cell entries and writes what it made of
# each where zcel_core's tests read them:
#
#   python tools/oracle/windows/make-entry-corpus.py
#   pwsh tools/oracle/windows/make-entry-cases.ps1 -Family fractions
#   pwsh tools/oracle/windows/make-entry-cases.ps1            # every family
#
# The entries are tools/oracle/windows/entry-cases/<family>.txt, one to a
# line (`\s` a leading or trailing space, `\\` a backslash). The results
# go to crates/zcel_core/src/entry/oracle/<family>.txt: a first line `Y`
# with the day Excel was asked (an entry without a year takes the current
# one), then one `E` line for each entry, its fields separated by tabs:
#
#   1  the entry
#   2  what the cell holds after the entry is typed into it
#   3  the number format Excel gave the cell
#   4  what the formula bar shows for the cell
#   5  VALUE("entry")
#   6  DATEVALUE("entry")
#   7  TIMEVALUE("entry")
#   8  NUMBERVALUE("entry")
#   9  "entry"+0
#   10 what the cell holds when the entry is a field of a CSV file opened
#   11 the number format of that cell
#   12 `typed`, or `assigned` when the keys could not be committed and
#      the entry was given to Range.Formula instead
#   13 the value of the formula, when typing the entry made one
#
# A value is written as make-function-cases.ps1 writes one (`n:`, `s:`,
# `b:`, `e:`, `blank`), or `f:` and the formula when Excel made the entry
# a formula, or `!` when Excel refused it.
#
# The entry is typed: its characters are posted as key messages to the
# grid window of our own Excel, followed by Enter, because Range.Formula
# does not read everything as typing does (it leaves `+1+2` as text and
# gives no currency format to a euro amount). The window is shown without
# being activated and off the screen, since Excel builds neither its
# editing nor its accessibility tree for a hidden window; no key is sent
# to whatever holds the focus. Each entry goes into the same cell, which
# is cleared of content and format afterwards, so that neither
# AutoComplete nor the extension of a column's formats can touch it. The
# formula bar is read through UI Automation, before Enter to check that
# every character arrived and afterwards for what it shows.
#
# The Excel is our own and is closed by its process id, taken from its
# window handle when it is made.
param(
    [string[]] $Family,
    [string] $Cases = (Join-Path $PSScriptRoot 'entry-cases'),
    [string] $Out = (Join-Path $PSScriptRoot '..\..\..\crates\zcel_core\src\entry\oracle'),
    # Where to write what Range.Formula made of each entry, to compare
    # with typing; nothing is written when it is not given.
    [string] $Assigned,
    # Asks only the functions again (fields 5 to 9), for the files that
    # are there; nothing is typed.
    [switch] $FunctionsOnly
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
if ($Assigned) { New-Item -ItemType Directory -Force $Assigned | Out-Null }
if (-not $Family) {
    $Family = Get-ChildItem $Cases -Filter *.txt | ForEach-Object { $_.BaseName }
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace EntryCases -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);'

$errors = @{
    -2146826288 = '#NULL!'; -2146826281 = '#DIV/0!'; -2146826273 = '#VALUE!'
    -2146826265 = '#REF!'; -2146826259 = '#NAME?'; -2146826252 = '#NUM!'
    -2146826246 = '#N/A'; -2146826245 = '#GETTING_DATA'; -2146826243 = '#SPILL!'
    -2146826242 = '#CONNECT!'; -2146826241 = '#BLOCKED!'; -2146826240 = '#UNKNOWN!'
    -2146826239 = '#FIELD!'; -2146826238 = '#CALC!'
}
$inv = [Globalization.CultureInfo]::InvariantCulture

function Escape([string] $s) {
    return $s.Replace('\', '\\').Replace("`t", '\t').Replace("`r", '\r').Replace("`n", '\n')
}

function Encode($v) {
    if ($null -eq $v) { return 'blank' }
    if ($v -is [double]) { return 'n:' + $v.ToString('R', $inv) }
    if ($v -is [bool]) { return 'b:' + $v.ToString().ToUpperInvariant() }
    if ($v -is [int]) {
        if ($errors.ContainsKey($v)) { return 'e:' + $errors[$v] }
        return "e:?$v"
    }
    if ($v -is [string]) { return 's:' + (Escape $v) }
    return "?:$($v.GetType().Name):$v"
}

# The entry of a line of a cases file.
function Unescape([string] $line) {
    $sb = [Text.StringBuilder]::new()
    for ($i = 0; $i -lt $line.Length; $i++) {
        $c = $line[$i]
        if ($c -eq '\' -and $i + 1 -lt $line.Length) {
            $i++
            switch ($line[$i]) {
                's' { [void]$sb.Append(' ') }
                't' { [void]$sb.Append("`t") }
                default { [void]$sb.Append($line[$i]) }
            }
        } else { [void]$sb.Append($c) }
    }
    return $sb.ToString()
}

# The entry as one field of a line: spaces at either end written `\s`.
function Field([string] $entry) {
    $t = Escape $entry
    $lead = $t.Length - $t.TrimStart(' ').Length
    $t = ('\s' * $lead) + $t.Substring($lead)
    $trail = $t.Length - $t.TrimEnd(' ').Length
    if ($trail) { $t = $t.Substring(0, $t.Length - $trail) + ('\s' * $trail) }
    return $t
}

# The entry as a text literal of a formula, in pieces no literal is too
# long for.
function Literal([string] $entry) {
    $pieces = for ($i = 0; $i -lt $entry.Length; $i += 200) {
        '"' + $entry.Substring($i, [Math]::Min(200, $entry.Length - $i)).Replace('"', '""') + '"'
    }
    return $pieces -join '&'
}

$x = New-Object -ComObject Excel.Application
$x.Visible = $false
$x.DisplayAlerts = $false
$ExcelPid = [uint32]0
[EntryCases.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$AE = [System.Windows.Automation.AutomationElement]
$TextPattern = [System.Windows.Automation.TextPattern]::Pattern
$KEYDOWN = 0x0100; $CHAR = 0x0102; $ENTER = 0x0D; $ESCAPE = 0x1B
try {
    $wb = $x.Workbooks.Add()
    $ws = $wb.Worksheets.Item(1)
    $fs = $wb.Worksheets.Add()
    $ws.Activate()
    $main = [IntPtr]$wb.Windows.Item(1).Hwnd
    # Shown without being activated (4) and off the screen, behind the
    # others (1), without being sized or activated (0x10).
    [EntryCases.User32]::SetWindowPos($main, [IntPtr]1, -4000, -4000, 1200, 800, 0x0010) | Out-Null
    [EntryCases.User32]::ShowWindow($main, 4) | Out-Null
    Start-Sleep -Milliseconds 1500
    $desk = [EntryCases.User32]::FindWindowEx($main, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [EntryCases.User32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    if ($grid -eq [IntPtr]::Zero) { throw 'no grid window' }
    $bar = $AE::FromHandle($main).FindFirst('Descendants',
        (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Formula Bar')))
    if ($null -eq $bar) { throw 'no formula bar' }
    function Bar { return $bar.GetCurrentPattern($TextPattern).DocumentRange.GetText(-1) }
    function Key($k) { [EntryCases.User32]::PostMessage($grid, $KEYDOWN, [IntPtr]$k, [IntPtr]1) | Out-Null }

    # Excel turns a call away while it is busy; ask again for a while.
    function Ask([scriptblock] $call) {
        for ($k = 0; ; $k++) {
            # The comma keeps an array whole on its way out.
            try { return , (& $call) } catch {
                if ($k -ge 40) { throw }
                Start-Sleep -Milliseconds 100
            }
        }
    }

    $cell = $ws.Range('B2')
    $formulas = $fs.Range('A1:E1')
    # What the functions and the arithmetic that read text make of an
    # entry: VALUE, DATEVALUE, TIMEVALUE, NUMBERVALUE and `+0`.
    function Functions([string] $e) {
        $lit = Literal $e
        $five = New-Object 'object[,]' 1, 5
        $five[0, 0] = "=VALUE($lit)"; $five[0, 1] = "=DATEVALUE($lit)"
        $five[0, 2] = "=TIMEVALUE($lit)"; $five[0, 3] = "=NUMBERVALUE($lit)"
        $five[0, 4] = "=$lit+0"
        Ask { $formulas.Formula2 = $five } | Out-Null
        $got = Ask { , $formulas.Value2 }
        return 1..5 | ForEach-Object { Encode $got[1, $_] }
    }

    if ($FunctionsOnly) {
        # The files are there: only fields 5 to 9 are asked again.
        foreach ($name in $Family) {
            $target = Join-Path $Out "$name.txt"
            $lines = [IO.File]::ReadAllLines($target, [Text.Encoding]::UTF8)
            for ($i = 0; $i -lt $lines.Count; $i++) {
                $parts = $lines[$i] -split "`t"
                if ($parts[0] -ne 'E') { continue }
                $script:current = Unescape $parts[1]
                $fn = Functions $script:current
                foreach ($k in 0..4) { $parts[5 + $k] = $fn[$k] }
                $lines[$i] = $parts -join "`t"
            }
            [IO.File]::WriteAllText($target, (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
            "asked the functions again for $target"
        }
        $Family = @()
    }
    foreach ($name in $Family) {
        $entries = [IO.File]::ReadAllLines((Join-Path $Cases "$name.txt"), [Text.Encoding]::UTF8) |
            Where-Object { $_ } | ForEach-Object { Unescape $_ }
        $rows = [Collections.Generic.List[string[]]]::new()
        $assignedRows = [Collections.Generic.List[string]]::new()
        $retyped = 0
        foreach ($e in $entries) {
            $script:current = $e
            Ask { $cell.Clear() } | Out-Null
            Ask { $cell.Select() } | Out-Null
            # Type it, checking in the formula bar that it all arrived.
            $arrived = $false
            for ($attempt = 0; $attempt -lt 3 -and -not $arrived; $attempt++) {
                foreach ($ch in $e.ToCharArray()) {
                    [EntryCases.User32]::PostMessage($grid, $CHAR, [IntPtr][int]$ch, [IntPtr]1) | Out-Null
                }
                for ($wait = 0; $wait -lt 25 -and -not $arrived; $wait++) {
                    Start-Sleep -Milliseconds 20
                    $arrived = (Bar) -ceq $e
                }
                if (-not $arrived) {
                    $retyped++
                    Key $ESCAPE
                    Start-Sleep -Milliseconds 250
                }
            }
            # Excel answers a reading while the cell is still being edited
            # but turns an action away, so selecting the cell again tells
            # that the entry was committed.
            $how = 'typed'
            $done = $false
            if ($arrived) {
                Key $ENTER
                for ($wait = 0; $wait -lt 60 -and -not $done; $wait++) {
                    Start-Sleep -Milliseconds 25
                    if ($wait -eq 30) { Key $ENTER }
                    try { $cell.Select() | Out-Null; $done = $true } catch { }
                }
            }
            if (-not $done) {
                # Still being edited: leave the edit and assign instead.
                $how = 'assigned'
                for ($k = 0; $k -lt 8 -and -not $done; $k++) {
                    Key $ESCAPE
                    Start-Sleep -Milliseconds 300
                    try { $cell.Clear() | Out-Null; $done = $true } catch { }
                }
                if (-not $done) { throw "stuck editing at $e" }
                try { $cell.Formula = $e } catch { $how = 'refused' }
            }
            $v = Ask { $cell.Value2 }
            $typed = if ($how -eq 'refused') { '!' }
                elseif (Ask { $cell.HasFormula }) { 'f:' + (Escape (Ask { $cell.Formula })) }
                else { Encode $v }
            if ($how -eq 'refused') { $how = 'assigned' }
            $format = Ask { $cell.NumberFormat }
            # Enter moved the selection on; the bar follows it back a
            # moment after the cell is selected again.
            Ask { $cell.Select() } | Out-Null
            $shown = ''
            for ($wait = 0; $wait -lt 40 -and $shown -eq ''; $wait++) {
                Start-Sleep -Milliseconds 10
                $shown = Escape (Bar)
            }
            $result = if ($typed.StartsWith('f:')) { Encode $v } else { '' }

            $fn = Functions $e

            $rows.Add(@((Field $e), $typed, $format, $shown) + $fn + @('', '', $how, $result))

            if ($Assigned) {
                $cell.Clear() | Out-Null
                $a = '!'
                try {
                    $cell.Formula = $e
                    $a = if ($cell.HasFormula) { 'f:' + (Escape $cell.Formula) } else { Encode $cell.Value2 }
                } catch { }
                $assignedRows.Add("$(Field $e)`t$a`t$($cell.NumberFormat)")
            }
        }

        # The same entries as the fields of a CSV file, one to a line.
        $csv = Join-Path ([IO.Path]::GetTempPath()) "zcel-entry-$name-$PID.csv"
        $fields = $entries | ForEach-Object {
            if ($_ -match '[,"]') { '"' + $_.Replace('"', '""') + '"' } else { $_ }
        }
        [IO.File]::WriteAllText($csv, (($fields -join "`r`n") + "`r`n"), [Text.UTF8Encoding]::new($true))
        $cb = $x.Workbooks.Open($csv)
        try {
            $cs = $cb.Worksheets.Item(1)
            $n = $entries.Count
            $values = $cs.Range("A1:A$n").Value2
            $texts = $cs.Range("A1:A$n").Formula
            for ($i = 1; $i -le $n; $i++) {
                $c = $cs.Cells.Item($i, 1)
                $t = $texts[$i, 1]
                $rows[$i - 1][9] = if ($t -is [string] -and $t.StartsWith('=') -and $c.HasFormula) {
                    'f:' + (Escape $t)
                } else { Encode $values[$i, 1] }
                $rows[$i - 1][10] = $c.NumberFormat
            }
        } finally {
            $cb.Close($false)
            Remove-Item $csv -ErrorAction SilentlyContinue
        }

        $result = [Collections.Generic.List[string]]::new()
        $result.Add("Y`t" + (Get-Date).ToString('yyyy-MM-dd', $inv))
        foreach ($r in $rows) { $result.Add("E`t" + ($r -join "`t")) }
        $target = Join-Path $Out "$name.txt"
        [IO.File]::WriteAllText($target, (($result -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
        if ($Assigned) {
            [IO.File]::WriteAllText((Join-Path $Assigned "$name.txt"), (($assignedRows -join "`n") + "`n"),
                [Text.UTF8Encoding]::new($false))
        }
        "wrote $($rows.Count) entries to $target ($retyped typed again)"
    }
    $wb.Close($false)
} catch {
    "failed at entry [$script:current]"
    throw
} finally {
    try { $x.Quit() } catch {}
    Start-Sleep -Milliseconds 500
    if ($ExcelPid -ne 0) {
        Stop-Process -Id $ExcelPid -Force -ErrorAction SilentlyContinue
    }
}
