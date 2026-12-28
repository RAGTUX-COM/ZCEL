# Types entries into an Excel of the script's own, on a private desktop, by
# keys posted to its window, and prints what the formula bar shows on the
# way and what the cells hold afterwards. zcel's rules for text cells,
# signs, undo inside an entry and mended formulas are what this showed on
# 2026-12-27 (crates/zcel/src/workbook/entry_tests.rs).
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/entry-keys.ps1 -Log keys.log [-ScriptArgs '-Only undo']
#
# The parts: `text` (cells formatted as Text), `signs` (entries begun with
# +, - and @, of signs-cases.txt), `words` (the same with a text above that
# suggests one, or a word to correct, and over two sheets), `undo` (Ctrl+Z
# and Ctrl+Y before Enter) and `slips` (formulas with a mistake, of
# slips-cases.txt); -Cases names another file for `signs` or `slips`. Alerts
# are off, as they stay on a private desktop, so Excel takes its own
# correction of a slip without asking: which ones it asks about first is not
# told. `REFUSED` is an entry whose message had to be closed.
#
# Ctrl and Alt are set in the state Excel's thread reads, since a posted
# key alone changes none.
param([ValidateSet('text', 'signs', 'words', 'undo', 'slips')] [string[]] $Only = @('text', 'signs', 'words', 'undo', 'slips'), [string] $Cases = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace ZcelEntry -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")]
public static extern uint GetWindowThreadProcessId(System.IntPtr window, out uint process);
[DllImport("kernel32.dll")]
public static extern uint GetCurrentThreadId();
[DllImport("user32.dll")]
public static extern bool AttachThreadInput(uint from, uint to, bool on);
[DllImport("user32.dll")]
public static extern bool GetKeyboardState(byte[] state);
[DllImport("user32.dll")]
public static extern bool SetKeyboardState(byte[] state);
[DllImport("user32.dll")]
public static extern bool IsWindowVisible(System.IntPtr window);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern int GetClassName(System.IntPtr window, System.Text.StringBuilder name, int size);
'@
$AE = [System.Windows.Automation.AutomationElement]
$None = [NullString]::Value
$enter, $escape, $back, $delete, $home_, $up, $left, $f2, $f4 = 0x0D, 0x1B, 0x08, 0x2E, 0x24, 0x26, 0x25, 0x71, 0x73
$ctrl, $shift, $alt = 0x11, 0x10, 0x12

$x = Start-OwnExcel -Seconds 900 -PrivateDesktop
try {
    $wb = $x.Workbooks.Add()
    $s = $wb.Worksheets.Item(1)
    Show-OwnExcel $x
    Start-Sleep 2
    $main = [IntPtr] $x.Hwnd
    $desk = [ZcelEntry.Win32]::FindWindowEx($main, [IntPtr]::Zero, 'XLDESK', $None)
    $grid = [ZcelEntry.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', $None)
    [uint32] $process = 0
    $thread = [ZcelEntry.Win32]::GetWindowThreadProcessId($grid, [ref] $process)
    $named = New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Formula Bar')
    $bar = $AE::FromHandle($main).FindFirst('Descendants', $named)

    function Bar { $bar.GetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1) }
    function Post($message, $w, $l) { [void] [ZcelEntry.Win32]::PostMessage($grid, $message, [IntPtr] $w, [IntPtr] $l) }
    function Key($key) {
        Post 0x100 $key 1
        Post 0x101 $key 0xC0000001L
        Start-Sleep -Milliseconds 120
    }
    function Put([string] $text) {
        foreach ($c in $text.ToCharArray()) { Post 0x102 ([int] $c) 1; Start-Sleep -Milliseconds 25 }
        Start-Sleep -Milliseconds 120
    }
    # A key with Ctrl, Shift or Alt held.
    function With($held, $key) {
        $me = [ZcelEntry.Win32]::GetCurrentThreadId()
        [void] [ZcelEntry.Win32]::AttachThreadInput($me, $thread, $true)
        try {
            $state = New-Object byte[] 256
            [void] [ZcelEntry.Win32]::GetKeyboardState($state)
            $state[$held] = 0x80
            [void] [ZcelEntry.Win32]::SetKeyboardState($state)
            if ($held -eq $alt) { Post 0x104 $key 0x20000001L; Post 0x105 $key 0xE0000001L }
            else { Post 0x100 $key 1; Post 0x101 $key 0xC0000001L }
            Start-Sleep -Milliseconds 260
            $state[$held] = 0
            [void] [ZcelEntry.Win32]::SetKeyboardState($state)
        } finally { [void] [ZcelEntry.Win32]::AttachThreadInput($me, $thread, $false) }
        Start-Sleep -Milliseconds 100
    }
    # Excel turns a call away while it is busy: ask again for a while.
    function Ask([scriptblock] $call) {
        for ($k = 0; ; $k++) {
            try { return , (& $call) } catch { if ($k -ge 30) { throw }; Start-Sleep -Milliseconds 100 }
        }
    }
    function Go($cell) { [void] (Ask { $cell.Select() }); Start-Sleep -Milliseconds 300 }
    # Begins an entry, again when Excel was not ready for its first keys.
    function Begin($cell, [string] $text) {
        foreach ($try in 1..4) {
            Go $cell
            Put $text
            if ((Bar).Trim().Length -ge $text.Trim().Length) { return }
            Key $escape; Key $escape
            Start-Sleep -Milliseconds 400
        }
        "(could not type $text)"
    }
    function Held($cell) {
        $v = Ask { $cell.Value2 }
        $kind = if ($null -eq $v) { 'blank' } else { $v.GetType().Name }
        "$kind [$v] formula [$(Ask { $cell.Formula })] format $(Ask { $cell.NumberFormat }) prefix [$(Ask { $cell.PrefixCharacter })]"
    }
    # Closes the message that keeps Excel from its work.
    function Close-Message {
        $h = [IntPtr]::Zero
        while (($h = [ZcelEntry.Win32]::FindWindowEx([IntPtr]::Zero, $h, $None, $None)) -ne [IntPtr]::Zero) {
            [uint32] $of = 0
            [void] [ZcelEntry.Win32]::GetWindowThreadProcessId($h, [ref] $of)
            $name = New-Object Text.StringBuilder 100
            [void] [ZcelEntry.Win32]::GetClassName($h, $name, 100)
            if ($of -eq $process -and "$name" -match '#32770|NUIDialog|bosa_sdm' -and [ZcelEntry.Win32]::IsWindowVisible($h)) {
                [void] [ZcelEntry.Win32]::PostMessage($h, 0x100, [IntPtr] $escape, [IntPtr] 1)
            }
        }
        Start-Sleep -Milliseconds 300
        Key $escape; Key $escape
    }
    function Enter-It($cell) {
        Key $enter
        foreach ($i in 1..8) {
            Start-Sleep -Milliseconds 100
            # A cell that can be changed says that the entry is made.
            try { [void] $s.Range('ZZ1').Clear(); return (Held $cell) } catch { }
        }
        Close-Message
        'REFUSED'
    }
    function Step($what) { "  $what -> [$(Bar)]" }
    function Fresh { [void] (Ask { $s.Cells.Clear() }); Start-Sleep -Milliseconds 200 }
    # A range as one object: through Ask, PowerShell would take it apart.
    function At($a) {
        for ($k = 0; ; $k++) {
            try { $r = $s.Range($a); return , $r } catch { if ($k -ge 30) { throw }; Start-Sleep -Milliseconds 100 }
        }
    }

    if ($Only -contains 'text') {
        '--- typed into a text cell'
        $c = (At 'B2')
        foreach ($e in '007', '1-2', '1/2', 'TRUE', '=1+1', '1234567890123456789', '5%', '+A1', '@SUM(A1)', "'007", "''x", '#N/A', ' 5') {
            Fresh; $c.NumberFormat = '@'; Begin $c $e
            $held = Enter-It $c; Go $c
            "$e | $held | bar [$(Bar)]"
        }
        '--- made text afterwards, then F2 and Enter'
        foreach ($e in '7', '=3+1', 'TRUE', '#N/A', 'abc') {
            Fresh; $c.Formula = $e; $c.NumberFormat = '@'; Go $c; Key $f2; "$e | $(Enter-It $c)"
        }
        '--- which formats are text'
        foreach ($f in '"ID "@', '[Red]@', '0;0;0;@', 'General;General;General;@') {
            Fresh; $c.NumberFormat = $f; Begin $c '007'; "$f | $(Enter-It $c)"
        }
        '--- a formula that reads a text cell, then F2 and Enter'
        foreach ($e in '=A1', '=A1+1', '=A1&"a"', '=LEN(A1)') {
            Fresh; (At 'A1').NumberFormat = '@'; (At 'A1').Value2 = 'x'
            Begin $c $e; $first = Enter-It $c; Go $c; Key $f2; "$e | $first | $(Enter-It $c)"
        }
        '--- Ctrl+Enter with a text cell active, then another'
        foreach ($active in 0, 1) {
            Fresh; (At 'A1:A2').NumberFormat = '@'
            Go (At 'A1:B2'); if ($active) { Key 0x09 }
            Put '007'; With $ctrl $enter
            foreach ($a in 'A1', 'A2', 'B1', 'B2') { "$a $(Held (At $a))" }
        }
        '--- items of a list'
        foreach ($n in 1..4) {
            Fresh; $c.NumberFormat = '@'; [void] $c.Validation.Delete()
            [void] $c.Validation.Add(3, 1, 1, '1,2,03,=1+1,TRUE'); Go $c
            With $alt 0x28; Start-Sleep -Milliseconds 500
            foreach ($q in 1..$n) { Key 0x28 }
            Key $enter; Start-Sleep -Milliseconds 300; "item $($n + 1) | $(Held $c)"
        }
        [void] $c.Validation.Delete()
        '--- under a list of text cells'
        foreach ($e in '1-2', '007', 'abc') {
            Fresh; (At 'J1:J6').NumberFormat = '@'
            foreach ($i in 1..6) { (At "J$i").Value2 = "00$i" }
            $under = At 'J7'; Begin $under $e; "$e | $(Enter-It $under)"
        }
        '--- Fill, Replace, Text to Columns, Flash Fill'
        Fresh; (At 'A1:A3').NumberFormat = '@'; (At 'A1').Value2 = '007'
        [void] (At 'A1').AutoFill((At 'A1:A3'), 0); "filled | $(Held (At 'A2'))"
        Fresh; (At 'A1:A2').NumberFormat = '@'; (At 'A1').Value2 = 'x07'; (At 'A2').Value2 = 'x1-2'
        [void] (At 'A1:A2').Replace('x', '', 2); "replaced | $(Held (At 'A1')) | $(Held (At 'A2'))"
        Fresh; (At 'A1').Value2 = '007,1-2'; (At 'B1:C1').NumberFormat = '@'
        [void] (At 'A1').TextToColumns((At 'B1'), 1, 1, $false, $false, $false, $true)
        "to columns | $(Held (At 'B1')) | $(Held (At 'C1'))"
        Fresh; (At 'A1').Value2 = 'a-007'; (At 'A2').Value2 = 'b-012'; (At 'A3').Value2 = 'c-0450'
        (At 'B1:B3').NumberFormat = '@'; (At 'B1').Value2 = '007'
        [void] (At 'B2').FlashFill(); "flash filled | $(Held (At 'B2'))"
    }

    if ($Only -contains 'signs') {
        '--- signs'
        $c = (At 'K6')
        foreach ($e in [IO.File]::ReadAllLines($(if ($Cases) { $Cases } else { "$PSScriptRoot\signs-cases.txt" }))) {
            if (-not $e -or $e.StartsWith('#')) { continue }
            Fresh; (At 'A5').Value2 = 4; (At 'A6').Value2 = 5
            Begin $c $e; "$e`t$(Enter-It $c)"
        }
        # A reference pointed at with the arrows, in a text cell too.
        foreach ($e in '-', '=1+') {
            Fresh; $c.NumberFormat = '@'; Begin $c $e; Key $up; Step "$e Up in a text cell"; Key $escape; Key $escape
        }
        Fresh
        Begin $c '+'; Key $up; Step '+ Up'; Key $escape; Key $escape
        Begin $c '@SUM('; Key $up; Step '@SUM( Up'; Key $escape; Key $escape
        Begin $c '@'; Key $up; "  @ Up -> [$(Bar)] $(Enter-It $c)"
        [void] $wb.Names.Add('rate', '=0.5')
        foreach ($e in '@rate', '@rate*2', '-rate') { Fresh; Begin $c $e; "$e, a name | $(Enter-It $c)" }
    }

    if ($Only -contains 'words') {
        '--- entries begun with a sign that a text above suggests or a correction changes'
        $c = (At 'K6')
        foreach ($p in @("'- milk", '- m'), @("'@ann", '@a'), @("'+49 30 123", '+4'), @("'-item", '-'), @("'1-2 b", '1-')) {
            Fresh; (At 'K5').Formula = $p[0]; Begin $c $p[1]; Step "$($p[1]) under $($p[0])"; "  $(Enter-It $c)"
        }
        foreach ($e in 'see (c) ', 'see (e)*2', 'see teh ', '-teh ', '- teh ', '+(e)*2', '=(e)*2', '- (c) ', '@teh ', '=teh ', '="teh "', '="(c)"', '="a"&"(c) ') {
            Fresh; Begin $c $e; Step $e; Key $escape; Key $escape
        }
        '--- one entry in two sheets, the other one formatted as Text, then this one'
        $other = $wb.Worksheets.Add([Type]::Missing, $s)
        foreach ($text in $other, $s) {
            Fresh; [void] $other.Cells.Clear(); $text.Range('B2').NumberFormat = '@'
            [void] $s.Select(); [void] $other.Select($false); [void] $s.Activate()
            Begin (At 'B2') '007'; Key $enter; Start-Sleep -Milliseconds 400
            [void] $s.Select()
            "$($text.Name) is Text | $(Held (At 'B2')) | $(Held $other.Range('B2'))"
        }
        # Ctrl+Enter over B2:B3, B2 being Text in the one, then the other.
        foreach ($text in $other, $s) {
            Fresh; [void] $other.Cells.Clear(); $text.Range('B2').NumberFormat = '@'
            [void] $s.Select(); [void] $other.Select($false); [void] $s.Activate()
            Begin (At 'B2:B3') '007'; With $ctrl $enter; Start-Sleep -Milliseconds 400
            [void] $s.Select()
            "Ctrl+Enter, $($text.Name) | $(Held (At 'B2')) | $(Held (At 'B3')) | $(Held $other.Range('B2')) | $(Held $other.Range('B3'))"
        }
    }

    if ($Only -contains 'undo') {
        '--- undo and redo before Enter'
        # Each case: what the cell holds, then keys. A string is typed,
        # Z and Y stand for Ctrl+Z and Ctrl+Y.
        function Run($held, $keys) {
            Fresh; $c = (At 'C3'); $c.Formula = $held
            "case [$held] $($keys -join ' ')"
            Go $c
            foreach ($k in $keys) {
                switch -CaseSensitive ($k) {
                    '{Z}' { With $ctrl 0x5A }
                    '{Y}' { With $ctrl 0x59 }
                    '{F2}' { Key $f2 }
                    '{F4}' { Key $f4 }
                    '{BS}' { Key $back }
                    '{DEL}' { Key $delete }
                    '{HOME}' { Key $home_ }
                    '{UP}' { Key $up }
                    '{SLEFT}' { With $shift $left }
                    default { Put $k }
                }
                Step $k
            }
            "  entered: $(Enter-It $c)"
        }
        Run '' @('abc def', '{Z}', '{Z}', '{Y}', '{Y}', 'q')
        Run 'keep' @('x', '{Z}', '{Z}')
        Run 'one two' @('{F2}', ' four', '{BS}', '{BS}', 'XY', '{HOME}', 'm', '{Z}', '{Z}', '{Z}', '{Y}', '{Y}')
        Run 'one two' @('{F2}', '{HOME}', '{DEL}', '{DEL}', '{Z}', '{Z}')
        Run 'one' @('{F2}', 'QQ', '{SLEFT}', '{SLEFT}', 'w', '{Z}', '{Z}')
        Run '=A1+B2' @('{F2}', '{F4}', '{Z}')
        Run '' @('=1+', '{UP}', '{UP}', '+', '{UP}', '{Z}', '{Z}', '{Z}', '{Z}')
        Run '' @('teh ', '{Z}', '{Z}')
        Run '' @('one', '{Z}', 'two', '{Y}')
        # Where the caret is, and what is selected: the last key shows it.
        Run 'one two' @('{F2}', '{HOME}', 'a', '{Z}', 'q')
        Run 'one two' @('{F2}', '{HOME}', 'a', '{Z}', '{Y}', 'q')
        Run 'one two' @('{F2}', '{HOME}', '{DEL}', '{Z}', 'q')
        Run 'one' @('{F2}', '{SLEFT}', '{SLEFT}', 'w', '{Z}', 'q')
        Run 'one' @('{F2}', '{SLEFT}', '{SLEFT}', '{DEL}', '{Z}', 'q')
        Run 'one' @('{F2}', '{SLEFT}', '{SLEFT}', '{BS}', '{Z}', 'q')
        Run 'one' @('{F2}', '{BS}', '{Z}', 'q')
        Run 'one' @('{F2}', '{BS}', '{BS}', '{Z}', 'q')
        Run 'one' @('{F2}', '{HOME}', '{DEL}', '{DEL}', '{Z}', '{Z}', 'q')
        Run 'one' @('{F2}', '{HOME}', '{DEL}', '{Z}', '{Y}', 'q')
        Run 'keep' @('x', '{Z}', 'q')
        Run 'keep' @('x', '{Z}', '{Y}', 'q')
        Run '=A1+B2' @('{F2}', '{F4}', '{Z}', 'q')
    }

    if ($Only -contains 'slips') {
        '--- formulas with a mistake'
        $c = (At 'C5')
        foreach ($e in [IO.File]::ReadAllLines($(if ($Cases) { $Cases } else { "$PSScriptRoot\slips-cases.txt" }))) {
            if (-not $e -or $e.StartsWith('#')) { continue }
            Fresh; foreach ($i in 1..3) { (At "A$i").Value2 = $i }
            Begin $c $e
            "$e`t$(Enter-It $c)"
        }
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
