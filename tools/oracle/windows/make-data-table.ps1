# Has Excel for Windows make the data table fixtures (Data > What-If
# Analysis > Data Table) in crates/zcel_io/tests/fixtures/excel-oracle
# (or $Out):
#
#   pwsh tools/oracle/windows/make-data-table.ps1 [-Out dir]
#
#   data-table-src.xlsx   "Src": input cells A1 and B1, a table down a
#                         column (results B5:B8, column input A1), a table
#                         along a row (results E5:H5, row input A1) and a
#                         table of two variables (results B12:E15, row
#                         input A1, column input B1).
#   data-table-manual.xlsx  one table in a book calculated automatically
#                         except for data tables.
#   data-table-ops.xlsx   one sheet per case below, each the "Src" sheet
#                         after the commands its name spells, done through
#                         COM (a range is written B5.B8, as a sheet's name
#                         holds no colon):
#                           ins r6-6     rows inserted (c for columns)
#                           del r6-6     rows deleted
#                           clr B5.B8    Range.ClearContents
#                           typ B6       5 entered in the cell
#                           sort A5.B8   sorted by its first column,
#                                        descending
#                           cut B5.B8 J5 cut and pasted at J5; cpy copies
#                           insc B6 d    cells inserted, shifting down (r:
#                                        right); delc deletes, shifting
#                                        up (u) or left (l)
#                         A command Excel refuses ends the case and leaves
#                         "refused" in Z1 of its sheet.
#
# `data_tables_change_as_excel_changes_them` in
# crates/zcel_io/tests/structure.rs does the same to "Src" in zcel and
# compares the tables saved with each sheet's.
#
# The files carry the name of the account that ran Excel: scrub them with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    # Cases to run in place of the list below, for trying a command out.
    [string[]] $Cases
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace DataTable -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[DataTable.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false

if (-not $Cases) {
    $Cases = @(
        # Rows and columns inserted and deleted around, through and over
        # the tables and their input cells.
        'ins r1-1', 'ins r2-3', 'ins r5-5', 'ins r6-6', 'ins r9-9', 'ins r12-12', 'ins r13-14',
        'ins r16-16', 'ins c1-1', 'ins c2-2', 'ins c3-3', 'ins c5-5', 'ins c6-6', 'ins c9-9',
        'del r1-1', 'del r2-3', 'del r4-4', 'del r5-5', 'del r6-6', 'del r5-8', 'del r4-8',
        'del r9-10', 'del r11-11', 'del r12-15', 'del r13-13', 'del r11-15', 'del r5-15',
        'del c1-1', 'del c2-2', 'del c3-3', 'del c4-4', 'del c5-8', 'del c6-6', 'del c2-5',
        'del c9-9',
        # Cells cleared and typed over.
        'clr B6.B6', 'clr B5.B8', 'clr B5.B9', 'clr B4.B8', 'clr A4.B8', 'clr A5.A8', 'clr E5.H5',
        'clr F5.G5', 'clr B12.E15', 'clr B12.E14', 'clr A11.E15', 'clr A1.B1', 'clr A1.Z30',
        'typ B6', 'typ B4', 'typ A6', 'typ A1', 'typ E5', 'typ C13',
        # Sorting.
        'sort A5.B8', 'sort A5.A8', 'sort A12.E15', 'sort G1.G4', 'sort A4.B9',
        # Cut, copied and pasted over.
        'cut B5.B8 J5', 'cut A4.B8 J4', 'cut B6.B7 J6', 'cut A1.A1 K1', 'cut B1.B1 K1',
        'cut A1.B1 K1', 'cut G1.G2 B6', 'cut G1.G4 B5', 'cut B12.E15 J12', 'cut A11.E15 J11',
        'cut E5.H5 J20', 'cut B5.B8 B6', 'cut A4.B8 A20',
        'cpy G1.G1 B6', 'cpy G1.G4 B5', 'cpy B5.B8 J5', 'cpy B6.B6 J6', 'cpy A4.B8 J4',
        'cpy B12.E15 J12',
        # Cells inserted and deleted.
        'insc B6.B6 d', 'insc B6.B6 r', 'insc B3.B3 d', 'insc A6.A6 r', 'insc A1.A1 d',
        'insc A1.A1 r', 'insc B5.B8 r', 'insc B5.B8 d', 'insc A12.E12 d', 'insc A10.E10 d',
        'insc D5.D5 r', 'insc C12.C12 d',
        'delc B6.B6 u', 'delc B6.B6 l', 'delc B5.B8 l', 'delc B5.B8 u', 'delc B3.B3 u',
        'delc A1.A1 u', 'delc A1.A1 l', 'delc A6.A6 l', 'delc A10.E10 u', 'delc D5.D5 l',
        'delc B12.E15 u', 'delc B12.E15 l'
    )
}

# The input cells, a column of numbers to copy from, and the three tables.
function Source($ws) {
    $m = [Type]::Missing
    $ws.Range('A1').Value2 = 10
    $ws.Range('B1').Value2 = 20
    for ($i = 1; $i -le 4; $i++) { $ws.Cells($i, 7).Value2 = $i * 7 }
    # Down a column: the formula over the results, the values to its left.
    $ws.Range('B4').Formula = '=A1*2'
    for ($i = 1; $i -le 4; $i++) { $ws.Cells(4 + $i, 1).Value2 = $i }
    $ws.Range('A4:B8').Table($m, $ws.Range('A1')) | Out-Null
    # Along a row: the formula left of the results, the values above.
    $ws.Range('D5').Formula = '=A1+1'
    for ($i = 1; $i -le 4; $i++) { $ws.Cells(4, 4 + $i).Value2 = $i * 10 }
    $ws.Range('D4:H5').Table($ws.Range('A1'), $m) | Out-Null
    # Two variables: the formula in the corner.
    $ws.Range('A11').Formula = '=A1*B1'
    for ($i = 1; $i -le 4; $i++) { $ws.Cells(11, 1 + $i).Value2 = $i; $ws.Cells(11 + $i, 1).Value2 = $i * 100 }
    $ws.Range('A11:E15').Table($ws.Range('A1'), $ws.Range('B1')) | Out-Null
}

function Run($ws, [string] $command) {
    $m = [Type]::Missing
    $words = $command.Trim() -split ' +'
    $range = $words[1].Replace('.', ':')
    switch ($words[0]) {
        { $_ -in 'ins', 'del' } {
            if ($words[1] -notmatch '^([rc])(\d+)-(\d+)$') { throw "bad lines $command" }
            $a = [int]$Matches[2]; $b = [int]$Matches[3]
            $lines = if ($Matches[1] -eq 'r') { "${a}:${b}" } else { "$([char](64 + $a)):$([char](64 + $b))" }
            if ($words[0] -eq 'ins') { $ws.Range($lines).Insert($m, $m) | Out-Null }
            else { $ws.Range($lines).Delete($m) | Out-Null }
        }
        'clr' { $ws.Range($range).ClearContents() | Out-Null }
        'typ' {
            # Through COM an entry in a table's results is dropped without
            # an error, where the window refuses it.
            $ws.Range($range).Value2 = 5
            if ($ws.Range($range).Value2 -ne 5) { throw 'the entry was not taken' }
        }
        'sort' {
            $first = $ws.Range($range).Cells(1, 1)
            $ws.Range($range).Sort($first, 2, $m, $m, 1, $m, 1, 2) | Out-Null
        }
        'cut' { $ws.Range($range).Cut($ws.Range($words[2])) | Out-Null }
        'cpy' { $ws.Range($range).Copy($ws.Range($words[2])) | Out-Null }
        'insc' { $ws.Range($range).Insert($(if ($words[2] -eq 'd') { -4121 } else { -4161 }), $m) | Out-Null }
        'delc' { $ws.Range($range).Delete($(if ($words[2] -eq 'u') { -4162 } else { -4159 })) | Out-Null }
        default { throw "unknown command $command" }
    }
}

try {
    # ---- The sheet zcel keeps --------------------------------------------
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $ws = $wb.Sheets(1); $ws.Name = 'Src'
    Source $ws
    $wb.SaveAs("$Out\data-table-src.xlsx", 51)
    $wb.Close($false)
    'data-table-src.xlsx'

    # ---- Automatic except for data tables --------------------------------
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $ws = $wb.Sheets(1); $ws.Name = 'Src'
    Source $ws
    $x.Calculation = 2    # xlCalculationSemiautomatic
    $wb.SaveAs("$Out\data-table-manual.xlsx", 51)
    $wb.Close($false)
    'data-table-manual.xlsx'

    # ---- One sheet per case ----------------------------------------------
    $wb = $x.Workbooks.Add()
    $x.Calculation = -4105    # xlCalculationAutomatic
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $first = $true
    foreach ($case in $Cases) {
        if ($first) { $ws = $wb.Sheets(1); $first = $false }
        else { $ws = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $ws.Name = $case
        Source $ws
        $verdict = 'done'
        foreach ($command in ($case -split ',')) {
            try { Run $ws $command }
            catch {
                $verdict = 'refused: ' + $_.Exception.Message
                $ws.Range('Z1').Value2 = 'refused'
                break
            }
        }
        $x.CutCopyMode = 0
        '{0,-32} {1}' -f $case, $verdict
    }
    $wb.SaveAs("$Out\data-table-ops.xlsx", 51)
    $wb.Close($false)
    'data-table-ops.xlsx'
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
