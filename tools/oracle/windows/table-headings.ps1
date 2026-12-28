# Watches what Excel makes of numbers, dates and formulas typed as a table's
# headings: beside the table, where the entry adds a column, and over a
# heading that is there. For each it says what the cell holds, how it shows,
# its format, the column's name, and the same after each Undo.
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/table-headings.ps1 -Log <file> [-ScriptArgs '-Only pattern']
#
# Entries are typed as key messages to the window of an Excel on the private
# desktop rundesk.ps1 makes, as only those are undone in Excel's steps.
# Nothing uses the clipboard, and AutoCorrect's options are read, not set.
param([string] $Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -Namespace ZcelHeadings -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
'@
$x = Start-OwnExcel -Seconds 800 -PrivateDesktop
try {
    Show-OwnExcel $x
    "grows tables: $($x.AutoCorrect.AutoExpandListRange)"
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $desk = [ZcelHeadings.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
    $grid = [ZcelHeadings.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    function Wait-Ready { for ($i = 0; $i -lt 60; $i++) { try { if ($x.Ready) { [void] $s.Range('A1').Formula; return } } catch {}; Start-Sleep -Milliseconds 100 } }
    function Type-In([string] $cell, [string] $text) {
        [void] $s.Range($cell).Select()
        Start-Sleep -Milliseconds 200
        foreach ($c in $text.ToCharArray()) { [void] [ZcelHeadings.Win32]::PostMessage($grid, 0x102, [IntPtr] [int] $c, [IntPtr] 1); Start-Sleep -Milliseconds 15 }
        Start-Sleep -Milliseconds 250
        [void] [ZcelHeadings.Win32]::PostMessage($grid, 0x100, [IntPtr] 0x0D, [IntPtr] 1)
        Start-Sleep -Milliseconds 600
        Wait-Ready
    }
    function Show-It([string] $of) {
        $c = $s.Range($of)
        $t = $s.ListObjects.Item(1)
        $kind = if ($null -eq $c.Value2) { 'empty' } else { $c.Value2.GetType().Name }
        "$kind [$($c.Formula)] shows [$($c.Text)] format $($c.NumberFormat) prefix [$($c.PrefixCharacter)] align $($c.HorizontalAlignment), table $($t.Range.Address(0, 0)) names $(($t.ListColumns | ForEach-Object { $_.Name }) -join ' | '), E3 [$($s.Range('E3').Formula)]"
    }
    function Undo-Once { try { if (-not $x.CommandBars.GetEnabledMso('Undo')) { return $false }; $x.CommandBars.ExecuteMso('Undo') } catch { return $false }; Start-Sleep -Milliseconds 500; Wait-Ready; $true }
    function Case([string] $name, [string] $of, [scriptblock] $do) {
        if ($name -notmatch $Only) { return }
        while ($s.ListObjects.Count) { $s.ListObjects.Item(1).Delete() }
        [void] $s.Cells.Clear()
        $s.Range('A1').Value2 = 'A'; $s.Range('B1').Value2 = 'B'
        foreach ($r in 2..4) { $s.Cells($r, 1).Value2 = $r; $s.Cells($r, 2).Value2 = 10 * $r }
        $t = $s.ListObjects.Add(1, $s.Range('A1:B4'), $null, 1); $t.Name = 'T' + (Get-Random)
        "=== $name"
        try {
            & $do
            "  after: $(Show-It $of)"
            for ($i = 1; $i -le 3; $i++) { if (-not (Undo-Once)) { "  undo ${i}: none"; break }; "  undo ${i}: $(Show-It $of)" }
        } catch { "  ! $($_.Exception.Message)" }
    }
    foreach ($e in '2024', '1/2/2026', '12%', '$5', '1.50', '1e3', 'TRUE', '=1+1', '=A2', '=TODAY()', '9:30', '#N/A', "'2024", '1 1/2', '0012') {
        Case "beside: $e" 'C1' { Type-In 'C1' $e }
        Case "over: $e" 'B1' { Type-In 'B1' $e }
    }
    Case 'beside, formatted 0.00: 2024' 'C1' { $s.Range('C1').NumberFormat = '0.00'; Type-In 'C1' '2024' }
    Case 'beside, formatted as dates: 46000' 'C1' { $s.Range('C1').NumberFormat = 'yyyy-mm-dd'; Type-In 'C1' '46000' }
    Case 'over, formatted 0.00: 2024' 'B1' { $s.Range('B1').NumberFormat = '0.00'; Type-In 'B1' '2024' }
    Case 'beside twice: 2024' 'D1' { Type-In 'C1' '2024'; Type-In 'D1' '2024' }
    Case 'beside, then read: 2024' 'C1' { $s.Range('E3').Formula = '=C1+1'; Type-In 'C1' '2024'; "  E3 $($s.Range('E3').Text), ISTEXT $($x.Evaluate('ISTEXT(C1)'))" }
    Case 'over, then read: 2024' 'B1' { $s.Range('E3').Formula = '=ISTEXT(B1)'; Type-In 'B1' '2024'; "  E3 $($s.Range('E3').Text)" }
    Case 'beside, over by COM: 2024' 'C1' { $s.Range('C1').Value2 = 2024 }
    Case 'in a data row: 2024' 'C1' { Type-In 'C3' '2024' }
    Case 'over by COM: 2024' 'B1' { $s.Range('B1').Value2 = 2024 }
    Case 'made a table over numbers' 'B1' { $s.ListObjects.Item(1).Unlist(); $s.Range('B1').NumberFormat = 'm/d/yyyy'; $s.Range('B1').Value2 = 46000; [void] $s.ListObjects.Add(1, $s.Range('A1:B4'), $null, 1) }
    Case 'emptied' 'B1' { [void] $s.Range('B1').ClearContents() }
    $wb.Saved = $true
} finally { Stop-OwnExcel $x }
