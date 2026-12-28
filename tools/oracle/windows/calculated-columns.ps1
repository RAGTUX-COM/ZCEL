# Watches what Excel for Windows does to a table's column when a formula or
# a value is entered in it: what fills, what each Undo takes back, and what
# the file says of the column after it (calculatedColumnFormula). Then it
# enters a table's bare name in a cell, a defined name, a validation and a
# conditional format, and reads each back, from Excel and from the file.
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/calculated-columns.ps1 -Log <file> -Seconds 900 [-ScriptArgs '-Only pattern -Folder dir']
#
# Entries are typed: letters are posted to the sheet's window of an Excel
# shown on the private desktop rundesk.ps1 makes, as only an entry made
# there is undone in Excel's steps. The script refuses to run elsewhere.
# AutoCorrect's options are read and said, never set: with "Fill formulas
# in tables to create calculated columns" off, this says little.
# Nothing here uses the clipboard, which the private desktop shares with the
# user's: cells are copied with Range.Copy(destination).
# PowerShell 7 and a desktop Excel.
param([string] $Only = '', [string] $Folder = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -Namespace ZcelCalculated -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")]
static extern uint GetWindowThreadProcessId(System.IntPtr window, System.IntPtr none);
[DllImport("kernel32.dll")]
static extern uint GetCurrentThreadId();
[DllImport("user32.dll")]
static extern bool AttachThreadInput(uint from, uint to, bool on);
[DllImport("user32.dll")]
static extern bool GetKeyboardState(byte[] keys);
[DllImport("user32.dll")]
static extern bool SetKeyboardState(byte[] keys);
// Enter with Ctrl held, for that window's own thread alone.
public static void CtrlEnter(System.IntPtr window) {
    uint to = GetWindowThreadProcessId(window, System.IntPtr.Zero), me = GetCurrentThreadId();
    AttachThreadInput(me, to, true);
    try {
        var was = new byte[256]; var with = new byte[256];
        GetKeyboardState(was); was.CopyTo(with, 0); with[0x11] = 0x80; with[0xA2] = 0x80;
        SetKeyboardState(with);
        PostMessage(window, 0x100, (System.IntPtr) 0x0D, (System.IntPtr) 1);
        System.Threading.Thread.Sleep(400);
        PostMessage(window, 0x101, (System.IntPtr) 0x0D, (System.IntPtr) 1);
        SetKeyboardState(was);
    } finally { AttachThreadInput(me, to, false); }
}
'@
$out = if ($Folder) { $Folder } else { Join-Path (Split-Path (Get-LedgerPath)) "calculated-$PID" }
[void] [IO.Directory]::CreateDirectory($out)
$x = Start-OwnExcel -Seconds 850 -PrivateDesktop
try {
    Show-OwnExcel $x
    $x.WindowState = -4143; $x.Left = 0; $x.Top = 0; $x.Width = 1100; $x.Height = 700
    "fills formulas: $($x.AutoCorrect.AutoFillFormulasInLists), grows tables: $($x.AutoCorrect.AutoExpandListRange)"
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    $s = $wb.Sheets.Item(1)
    $desk = [ZcelCalculated.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelCalculated.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    function Wait-Ready { for ($i = 0; $i -lt 40; $i++) { if ($x.Ready) { try { [void] $s.Range('A1').Formula; return } catch {} }; Start-Sleep -Milliseconds 100 } }
    function Type-In([string] $cell, [string] $text, [switch] $Ctrl) {
        [void] $s.Range($cell).Select()
        Start-Sleep -Milliseconds 200
        foreach ($c in $text.ToCharArray()) { [void] [ZcelCalculated.Win32]::PostMessage($grid, 0x102, [IntPtr] [int] $c, [IntPtr] 1); Start-Sleep -Milliseconds 15 }
        Start-Sleep -Milliseconds 250
        if ($Ctrl) { [ZcelCalculated.Win32]::CtrlEnter($grid) } else {
            [void] [ZcelCalculated.Win32]::PostMessage($grid, 0x100, [IntPtr] 0x0D, [IntPtr] 1)
            [void] [ZcelCalculated.Win32]::PostMessage($grid, 0x101, [IntPtr] 0x0D, [IntPtr] 0xC0000001L)
        }
        Start-Sleep -Milliseconds 500
        Wait-Ready
    }
    function Show-Column([string] $of) { ($s.Range($of).Cells | ForEach-Object { if ($_.Formula -ne '') { $_.Formula } else { '.' } }) -join ' ' }
    function Show-State([string] $of) { "$(Show-Column $of), table $($s.ListObjects.Item(1).Range.Address(0, 0))" }
    # Application.Undo undoes its own undo the second time: this is the
    # button's, which goes on back.
    function Undo-Once { try { if (-not $x.CommandBars.GetEnabledMso('Undo')) { return $false }; $x.CommandBars.ExecuteMso('Undo') } catch { "  ! undo: $($_.Exception.Message)" | Out-Host; return $false }; Start-Sleep -Milliseconds 400; Wait-Ready; $true }
    # A table A1:C6 with numbers in A and B; what C holds is the case's.
    $script:n = 0
    function New-Table([object[]] $c) {
        while ($s.ListObjects.Count) { $s.ListObjects.Item(1).Delete() }
        [void] $s.Cells.Clear()
        $s.Range('A1').Value2 = 'A'; $s.Range('B1').Value2 = 'B'; $s.Range('C1').Value2 = 'C'
        foreach ($r in 2..6) { $s.Cells($r, 1).Value2 = $r; $s.Cells($r, 2).Value2 = 10 * $r }
        $t = $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1)
        $script:n++
        $t.Name = "List$($script:n)"
        if ($c.Count -eq 1) { $s.Range('C2:C6').Formula = [string] $c[0] }
        elseif ($c.Count) { foreach ($r in 0..4) { if ($c[$r]) { $s.Cells($r + 2, 3).Value2 = [double] $c[$r] } } }
    }
    function Read-File([string] $name) {
        $path = Join-Path $out "$name.xlsx"
        $wb.SaveCopyAs($path)
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($path)
        try {
            foreach ($e in $zip.Entries) {
                if ($e.FullName -notmatch 'tables/table|workbook.xml$|sheet1.xml$') { continue }
                $reader = New-Object IO.StreamReader($e.Open()); $text = $reader.ReadToEnd(); $reader.Dispose()
                foreach ($m in [regex]::Matches($text, '<calculatedColumnFormula.*?</calculatedColumnFormula>|<definedName .*?</definedName>|<formula1>.*?</formula1>|<cfRule.*?</cfRule>|<c r="E\d+"[^>]*><f.*?</f>')) { "    $($m.Value)" }
            }
        } finally { $zip.Dispose() }
    }
    function Case([string] $name, [string] $of, [scriptblock] $do) {
        if ($name -notmatch $Only) { return }
        "=== $name"
        try {
            & $do
            "  after: $(Show-State $of)"
            Read-File ($name -replace '[^\w]+', '-')
            for ($i = 1; $i -le 3; $i++) { $was = Show-State $of; if (-not (Undo-Once)) { "  undo ${i}: none"; break }; $now = Show-State $of; "  undo ${i}: $now"; if ($now -eq $was) { break } }
        } catch { "  ! $($_.Exception.Message)" }
    }
    Case 'formula in an empty column' 'C2:C6' { New-Table @(); Type-In 'C3' '=A3*2' }
    Case 'calculated column changed' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=A4*3' }
    Case 'calculated column changed in its last row' 'C2:C6' { New-Table '=A2*2'; Type-In 'C6' '=A6*3' }
    Case 'structured, changed' 'C2:C6' { New-Table '=[@A]*2'; Type-In 'C4' '=[@A]*3' }
    Case 'the same formula again' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=A4*2' }
    Case 'value typed over' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '7' }
    Case 'value typed over, then another cell changed' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '7'; Type-In 'C5' '=A5*3' }
    Case 'value typed over, then a formula in it' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '7'; Type-In 'C4' '=A4*3' }
    Case 'value typed over, then the column formula in it' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '7'; Type-In 'C4' '=A4*2' }
    Case 'two values typed over, then another cell changed' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '7'; Type-In 'C3' '8'; Type-In 'C5' '=A5*3' }
    Case 'cell emptied, then another cell changed' 'C2:C6' { New-Table '=A2*2'; [void] $s.Range('C4').ClearContents(); Type-In 'C5' '=A5*3' }
    Case 'fill undone, then another cell changed' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=A4*3'; [void] (Undo-Once); "  one undo: $(Show-Column 'C2:C6')"; Type-In 'C5' '=A5*4' }
    Case 'fill undone, then the same cell changed' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=A4*3'; [void] (Undo-Once); Type-In 'C4' '=A4*4' }
    Case 'column of values' 'C2:C6' { New-Table 1, 2, 3, 4, 5; Type-In 'C4' '=A4*3' }
    Case 'one value, the rest empty' 'C2:C6' { New-Table 1, $null, $null, $null, $null; Type-In 'C4' '=A4*3' }
    Case 'value typed over, then a row added' 'C2:C7' { New-Table '=A2*2'; Type-In 'C4' '7'; Type-In 'A7' '7' }
    Case 'all but one typed over, then a row added' 'C2:C7' { New-Table '=A2*2'; foreach ($r in 2..5) { Type-In "C$r" '7' }; Type-In 'A7' '7' }
    Case 'every value typed over, then a row added' 'C2:C7' { New-Table '=A2*2'; foreach ($r in 2..6) { Type-In "C$r" '7' }; Type-In 'A7' '7' }
    Case 'every value typed over, then a formula' 'C2:C6' { New-Table '=A2*2'; foreach ($r in 2..6) { Type-In "C$r" '7' }; Type-In 'C4' '=A4*3' }
    Case 'Ctrl+Enter over two cells' 'C2:C6' { New-Table '=A2*2'; Type-In 'C3:C4' '=A3*3' -Ctrl }
    Case 'Ctrl+Enter over two cells of an empty column' 'C2:C6' { New-Table @(); Type-In 'C3:C4' '=A3*3' -Ctrl }
    Case 'Ctrl+Enter over the column' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2:C6' '=A2*3' -Ctrl }
    Case 'Ctrl+Enter over one cell' 'C2:C6' { New-Table '=A2*2'; Type-In 'C3' '=A3*3' -Ctrl }
    Case 'copied over one cell' 'C2:C6' { New-Table '=A2*2'; $s.Range('F4').Formula = '=D4*3'; [void] $s.Range('F4').Copy($s.Range('C4')) }
    Case 'copied over a cell of an empty column' 'C2:C6' { New-Table @(); $s.Range('F4').Formula = '=D4*3'; [void] $s.Range('F4').Copy($s.Range('C4')) }
    Case 'copied over two cells' 'C2:C6' { New-Table '=A2*2'; $s.Range('F4').Formula = '=D4*3'; [void] $s.Range('F4').Copy($s.Range('C4:C5')) }
    Case 'two formulas copied over two cells' 'C2:C6' { New-Table '=A2*2'; $s.Range('F4:F5').Formula = '=D4*3'; [void] $s.Range('F4:F5').Copy($s.Range('C4')) }
    Case 'formula copied over another table column too' 'C2:C6' { New-Table '=A2*2'; $s.Range('E4').Value2 = 5; $s.Range('F4').Formula = '=D4*3'; [void] $s.Range('E4:F4').Copy($s.Range('B4')) }
    Case 'column emptied, then a row added' 'C2:C7' { New-Table '=A2*2'; [void] $s.Range('C2:C6').ClearContents(); Type-In 'A7' '7' }
    Case 'column emptied, then a formula' 'C2:C6' { New-Table '=A2*2'; [void] $s.Range('C2:C6').ClearContents(); Type-In 'C4' '=A4*3' }
    Case 'column overwritten in one go, then a row added' 'C2:C7' { New-Table '=A2*2'; Type-In 'C2:C6' '7' -Ctrl; Type-In 'A7' '7' }
    Case 'a table of one row, then a row added' 'C2:C3' { New-Table '=A2*2'; [void] $s.Range('3:6').Delete(); Type-In 'C2' '=A2*3'; Type-In 'A3' '7' }
    Case 'copied beside the table' 'D2:D6' { New-Table '=A2*2'; $s.Range('F4').Formula = '=C4*3'; [void] $s.Range('F4').Copy($s.Range('D4')) }
    Case 'filtered, calculated column changed' 'C2:C6' { New-Table '=A2*2'; [void] $s.ListObjects.Item(1).Range.AutoFilter(1, '>3'); Type-In 'C5' '=A5*3' }
    Case 'filtered, formula in an empty column' 'C2:C6' { New-Table @(); [void] $s.ListObjects.Item(1).Range.AutoFilter(1, '>3'); Type-In 'C5' '=A5*3' }
    Case 'formula beside the table' 'D1:D6' { New-Table '=A2*2'; Type-In 'D4' '=A4*3' }
    Case 'formula beside the table, a cell there taken' 'D1:D6' { New-Table '=A2*2'; $s.Range('D6').Value2 = 9; Type-In 'D4' '=A4*3' }
    Case 'value beside the table' 'D1:D6' { New-Table '=A2*2'; Type-In 'D4' '5' }
    Case 'reference that would leave the sheet' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=A2*3' }
    Case 'leaves the sheet' 'C2:C6' { New-Table '=A2*2'; Type-In 'C6' '=A1*3' }
    Case 'row under the table' 'C2:C7' { New-Table '=A2*2'; Type-In 'A7' '7' }
    Case 'formula under the table in the calculated column' 'C2:C7' { New-Table '=A2*2'; Type-In 'C7' '=A7*3' }
    Case 'formula under an empty column' 'C2:C7' { New-Table @(); Type-In 'C7' '=A7*3' }
    # What makes a column calculated, and what does not.
    Case 'made a table over formulas, then one changed' 'C2:C6' { New-Table @(); $s.ListObjects.Item(1).Unlist(); $s.Range('C2:C6').Formula = '=A2*2'; [void] $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1); Read-File 'made-over'; Type-In 'C4' '=A4*3' }
    Case 'made a table over formulas, then a row added' 'C2:C7' { New-Table @(); $s.ListObjects.Item(1).Unlist(); $s.Range('C2:C6').Formula = '=A2*2'; [void] $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1); Type-In 'A7' '7' }
    Case 'made a table over formulas but one, then a row added' 'C2:C7' { New-Table @(); $s.ListObjects.Item(1).Unlist(); $s.Range('C2:C6').Formula = '=A2*2'; $s.Range('C4').Value2 = 7; [void] $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1); Type-In 'A7' '7' }
    # Which formula a table made over a column that is not all one takes.
    foreach ($mix in @('7', '=A3*2', '=A4*2', '=A5*2', '=A6*2'), @('=A2*2', '=A3*2', '7', '8', '9'), @('=A2*2', '7', '8', '9', '9'), @('7', '8', '9', '9', '=A6*2'), @('=A2*3', '=A3*2', '=A4*2', '=A5*2', '=A6*2'), @('=A2*2', '=A3*2', '=A4*3', '=A5*3', '=A6*3'), @('', '=A3*2', '=A4*2', '=A5*2', '=A6*2'), @('=A2*2', '', '', '', '')) {
        Case "made a table over $($mix -join ' ')" 'C2:C6' { New-Table @(); $s.ListObjects.Item(1).Unlist(); foreach ($r in 0..4) { $s.Cells($r + 2, 3).Formula = $mix[$r] }; [void] $s.ListObjects.Add(1, $s.Range('A1:C6'), $null, 1) }
    }
    Case 'a table of one row, typed over, then a row added' 'C2:C3' { New-Table '=A2*2'; [void] $s.Range('3:6').Delete(); Type-In 'C2' '7'; Type-In 'A3' '7' }
    Case 'Ctrl+Enter of a value and a formula left' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2:C5' '7' -Ctrl; Type-In 'C6' '7' }
    Case 'cells of one column typed over in one go but the last' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2:C5' '=A2*5' -Ctrl; Type-In 'C6' '=A6*5'; Read-File 'whole-again'; Type-In 'C3' '=A3*9' }
    foreach ($size in @(3, 1), @(4, 1), @(10, 1), @(10, 2), @(10, 3), @(10, 4), @(20, 3), @(20, 5), @(20, 7), @(20, 9)) {
        Case "made a table of $($size[0]) rows, $($size[1]) of them odd" 'C2:C3' { New-Table @(); $s.ListObjects.Item(1).Unlist(); $end = $size[0] + 1; $s.Range("A2:B$end").Value2 = 1; $s.Range("C2:C$end").Formula = '=A2*2'; $s.Range("C3:C$($size[1] + 2)").Value2 = 7; [void] $s.ListObjects.Add(1, $s.Range("A1:C$end"), $null, 1) }
    }
    Case 'the table made longer' 'C2:C8' { New-Table '=A2*2'; Type-In 'C4' '7'; $s.ListObjects.Item(1).Resize($s.Range('A1:C8')) }
    Case 'made longer over cells taken' 'C2:C8' { New-Table '=A2*2'; $s.Range('C8').Value2 = 9; $s.Range('A7').Value2 = 1; $s.ListObjects.Item(1).Resize($s.Range('A1:C8')) }
    Case 'two rows inserted at the top' 'C2:C8' { New-Table '=A2*2'; [void] $s.Range('2:3').Insert() }
    Case 'cells inserted in the table' 'C2:C7' { New-Table '=A2*2'; [void] $s.Range('A4:C4').Insert(-4121) }
    Case 'a row inserted in a column of formulas the table does not know' 'C2:C7' { New-Table 1, 2, 3, 4, 5; Type-In 'C2:C5' '=A2*3' -Ctrl; Type-In 'C6' '=A6*3'; [void] $s.Range('4:4').Insert() }
    Case 'resized over a column of formulas, then one changed' 'D2:D6' { New-Table '=A2*2'; $s.Range('D2:D6').Formula = '=A2*5'; $s.ListObjects.Item(1).Resize($s.Range('A1:D6')); Read-File 'resized-over'; Type-In 'D4' '=A4*3' }
    Case 'filled down a column of values' 'C2:C6' { New-Table 1, 2, 3, 4, 5; $s.Range('C2').Formula = '=A2*4'; "  one: $(Show-State 'C2:C6')"; [void] $s.Range('C2:C6').FillDown(); Read-File 'filled'; Type-In 'C4' '=A4*3' }
    Case 'filled down part of a calculated column' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2:C3' '=A2*5' -Ctrl; [void] $s.Range('C3:C5').FillDown(); "  filled: $(Show-State 'C2:C6')"; Read-File 'part-filled'; Type-In 'C6' '=A6*3' }
    Case 'all others hold a formula not the column''s' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2:C5' '=A2*3' -Ctrl; Type-In 'C6' '=A6*4' }
    Case 'all others hold a formula, the column had values' 'C2:C6' { New-Table 1, 2, 3, 4, 5; Type-In 'C2:C5' '=A2*3' -Ctrl; Type-In 'C6' '=A6*4' }
    Case 'all others hold a formula, the last put in too' 'C2:C6' { New-Table 1, 2, 3, 4, 5; Type-In 'C2:C5' '=A2*3' -Ctrl; Type-In 'C6' '=A6*3'; Read-File 'last-too'; Type-In 'C4' '=A4*7' }
    Case 'emptied one by one, then a formula' 'C2:C6' { New-Table '=A2*2'; foreach ($r in 2..6) { [void] $s.Range("C$r").ClearContents() }; Read-File 'one-by-one'; Type-In 'C4' '=A4*3' }
    Case 'emptied in two, then a row added' 'C2:C7' { New-Table '=A2*2'; [void] $s.Range('C2:C4').ClearContents(); [void] $s.Range('C5:C6').ClearContents(); Type-In 'A7' '7' }
    Case 'an array formula among empty cells' 'C2:C6' { New-Table @(); $s.Range('C3').FormulaArray = '=SUM(A2:A4*2)'; Type-In 'C5' '=A5*3' }
    Case 'an array formula in a calculated column' 'C2:C6' { New-Table '=A2*2'; $s.Range('C3').FormulaArray = '=A3*2'; Type-In 'C5' '=A5*3'; "  C3 array $($s.Range('C3').HasArray)" }
    Case 'a formula that spills' 'C2:C6' { New-Table @(); Type-In 'C3' '=SEQUENCE(2)' }
    Case 'an entry over two rows of a filter' 'C2:C6' { New-Table '=A2*2'; [void] $s.ListObjects.Item(1).Range.AutoFilter(1, '>3'); Type-In 'C4:C6' '=A4*3' -Ctrl }
    Case 'a row inserted, one odd' 'C2:C7' { New-Table '=A2*2'; Type-In 'C4' '7'; [void] $s.Range('4:4').Insert() }
    Case 'a row of the table inserted' 'C2:C7' { New-Table '=A2*2'; Type-In 'C4' '7'; [void] $s.ListObjects.Item(1).ListRows.Add(3) }
    Case 'the first row deleted, odd next' 'C2:C5' { New-Table '=A2*2'; Type-In 'C3' '7'; [void] $s.Range('2:2').Delete() }
    Case 'sorted, reading another row' 'C2:C6' { New-Table '=A1&"x"'; [void] $s.Range('A1:C6').Sort($s.Range('A1'), 2, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 1) }
    Case 'sorted, reading its row' 'C2:C6' { New-Table '=A2*2'; Type-In 'C2' '7'; [void] $s.Range('A1:C6').Sort($s.Range('A1'), 2, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 1) }
    Case 'typed in grouped sheets' 'C2:C6' { New-Table '=A2*2'; $two = $wb.Sheets.Add([Type]::Missing, $s); $s.Activate(); [void] $wb.Sheets.Item([object[]] ($s.Name, $two.Name)).Select(); Type-In 'C4' '=A4*3'; [void] $s.Select(); "  the other sheet: C4 $($two.Range('C4').Formula)"; [void] $two.Delete() }
    Case 'the same formula by another way of writing' 'C2:C6' { New-Table '=A2*2'; Type-In 'C4' '=a4 * 2' }
    # What becomes of a column's formula that reads another table.
    function New-Other { $two = $wb.Sheets.Add([Type]::Missing, $s); $s.Activate(); $two.Range('A1').Value2 = 'Q'; $two.Range('A2').Value2 = 4; $two.Range('A3').Value2 = 5; $t = $two.ListObjects.Add(1, $two.Range('A1:A3'), $null, 1); $t.Name = "Other$($script:n)"; $two }
    foreach ($what in 'renamed', 'column renamed', 'converted', 'deleted', 'column deleted', 'sheet deleted', 'sheet renamed') {
        Case "the other table $what" 'C2:C6' {
            New-Table @(); $two = New-Other; $other = $two.ListObjects.Item(1).Name
            $s.Range('C2:C6').Formula2 = "=A2*SUM($other[Q])+ROWS($other)+'$($two.Name)'!A2"
            [void] $wb.Names.Add('Reads', "=SUM($other[[#All],[Q]])")
            Type-In 'C4' '7'
            switch ($what) {
                'renamed' { $two.ListObjects.Item(1).Name = "New$other" }
                'column renamed' { $two.Range('A1').Value2 = 'Quantity' }
                'converted' { $two.ListObjects.Item(1).Unlist() }
                'deleted' { $two.ListObjects.Item(1).Delete() }
                'column deleted' { $two.Range('B1').Value2 = 'R'; [void] $two.ListObjects.Item(1).Resize($two.Range('A1:B3')); [void] $two.Range('A:A').Delete() }
                'sheet deleted' { [void] $two.Delete(); $two = $null }
                'sheet renamed' { $two.Name = 'Second one' }
            }
            "  name: $($wb.Names.Item('Reads').RefersTo)"
            Read-File "other-$what"
            if ($two) { [void] $two.Delete() }
            $wb.Names.Item('Reads').Delete()
        }
    }
    Case 'the sheet copied' 'C2:C6' {
        New-Table @(); $own = $s.ListObjects.Item(1).Name
        $s.Range('C2:C6').Formula2 = "=[@A]*2+SUM($own[B])+ROWS($own)"
        Type-In 'C4' '7'
        [void] $s.Copy([Type]::Missing, $s); $two = $x.ActiveSheet
        "  its table $($two.ListObjects.Item(1).Name): $($two.Range('C5').Formula2)"
        Read-File 'copied-sheet'
        [void] $two.Delete(); $s.Activate()
    }

    # The same column in a file that does not say it is calculated.
    if ('no calculatedColumnFormula in the file' -match $Only) {
        '=== no calculatedColumnFormula in the file'
        New-Table '=A2*2'
        $path = Join-Path $out 'unsaid.xlsx'
        $wb.SaveCopyAs($path)
        Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::Open($path, 'Update')
        try {
            foreach ($e in @($zip.Entries | Where-Object { $_.FullName -match 'tables/table' })) {
                $reader = New-Object IO.StreamReader($e.Open()); $text = $reader.ReadToEnd(); $reader.Dispose()
                $name = $e.FullName; $e.Delete()
                $writer = New-Object IO.StreamWriter($zip.CreateEntry($name).Open())
                $writer.Write(($text -replace '<calculatedColumnFormula>.*?</calculatedColumnFormula>', '')); $writer.Dispose()
            }
        } finally { $zip.Dispose() }
        $first = $wb, $s, $grid
        $wb = $x.Workbooks.Open($path); $s = $wb.Sheets.Item(1); $wb.Activate(); Start-Sleep 1
        $grid = [ZcelCalculated.Win32]::FindWindowEx([ZcelCalculated.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value), [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
        Type-In 'A7' '7'
        "  a row added: $(Show-State 'C2:C7')"
        Type-In 'C4' '=A4*3'
        "  one changed: $(Show-State 'C2:C7')"
        Read-File 'unsaid-changed'
        $wb.Close($false)
        $wb, $s, $grid = $first
        $wb.Activate()
    }
    if ('bare names' -match $Only) {
        "=== bare names"
        New-Table '=A2*2'
        $name = $s.ListObjects.Item(1).Name
        $e = 8
        foreach ($f in "=ROWS(NAME)", "=SUM(NAME)", "=ROWS(NAME[])", "=SUM(NAME[#All])", "=NAME", "=INDEX(NAME,2,1)", "=SUM(NAME,1)", "=SUM((NAME,A1))", "=SUM(NAME A3:C3)", "=NAME:A1", "=ROWS(name)", "=ROWS([Book]!NAME)", "=ROWS(Sheet1!NAME)", '=INDIRECT("NAME")', '=ROWS(INDIRECT("NAME"))', "=ISREF(NAME)", "=VLOOKUP(4,NAME,3,FALSE)") {
            $f = $f.Replace('NAME', $name).Replace('name)', "$($name.ToLower()))").Replace('[Book]', $wb.Name)
            $c = $s.Range("E$e")
            try { $c.Formula2 = $f; "  $f -> $($c.Formula2), Formula $($c.Formula), shows $($c.Text), spills $($c.HasSpill)" } catch { "  $f refused" }
            [void] $c.ClearContents()
            $e += 1
        }
        Type-In 'E8' "=ROWS($name)"
        "  typed: $($s.Range('E8').Formula2) shows $($s.Range('E8').Text)"
        $s.Range('E9').Formula2 = "=SUM($name)"
        foreach ($d in @('Whole', "=$name"), @('Count', "=ROWS($name)"), @('Part', "=$name[B]")) {
            try { $made = $wb.Names.Add($d[0], $d[1]); "  name $($d[1]) -> $($made.RefersTo)" } catch { "  name $($d[1]) refused: $($_.Exception.Message)" }
        }
        $s.Range('E10').Formula2 = '=ROWS(Whole)'; "  ROWS(Whole) $($s.Range('E10').Text)"
        $row = 12
        foreach ($d in "=$name", "=$name[B]", "=ROWS($name)", '=Whole', '=Part', "=INDIRECT(`"$name[B]`")") {
            $c = $s.Range("H$row"); $row++
            try { [void] $c.Validation.Add(3, 1, 1, $d); "  list $d -> $($c.Validation.Formula1)" } catch { "  list $d refused: $($_.Exception.Message)" }
        }
        $c = $s.Range("H20")
        try { [void] $c.Validation.Add(7, 1, 1, "=ROWS($name)>2"); "  custom -> $($c.Validation.Formula1)" } catch { "  custom validation refused: $($_.Exception.Message)" }
        foreach ($d in "=ROWS($name)>2", "=SUM($name[B])>2", "=ROWS(Whole)>2") {
            try { $made = $s.Range('H22').FormatConditions.Add(2, 0, $d); "  conditional $d -> $($made.Formula1)" } catch { "  conditional $d refused: $($_.Exception.Message)" }
        }
        Read-File 'bare-names'
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x; if (-not $Folder) { Remove-Item -LiteralPath $out -Recurse -Force -ErrorAction SilentlyContinue } }
