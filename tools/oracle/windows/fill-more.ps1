# What Excel fills in for each choice of AutoFill Options from cells of many
# kinds (Range.AutoFill with its type, no mouse and no clipboard): quarters,
# ordinals and numbers at the start of texts, lists out of step, dates with a
# time, empty cells among numbers, and blocks of several lanes.
#
#     pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/fill-more.ps1 -Log fill.log
#
# writes crates/zcel_core/tests/oracle/fill-more.txt, which says how to read
# it and is held by zcel_core/src/fill/kinds.rs. Some fills over weekdays are
# left out, whose rule was not found: "Fri, Thu" gives Tue, Wed, Thu, Fri, Mon,
# "Mon, Sat" only Mon, and dates a month but for a day or two apart that end in
# February go on by days of March near its end.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\fill-more.txt")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$seeds = @(
    '5,', ',5', '1,,3', '5,,', '1,2,,', 'a,1,2', 'a,1,b,2', '1,a,3,b', '1,2,a,5,9', 'a,d46000', 'd46000,1',
    '1,d46000', 'a,,1', 'x,5,', 'TRUE,1', '=1+1,5', '5,=1+1', 'd46053,d46022', 'd46022,d45991,d45961',
    'd46001,d46000', 'd46010,d46003', 'd46081,d46053', 'd45688,d45716', 'd45350,d45716', 'd46023,d46054,d46082',
    'd46023.5', 'd46023.5,d46024.5', 't.5,t.75', 't.9', 't.25,a', 'd46023,d46023', 'd46023,d46113', 'd46053,d46142',
    'd46022,d46387', 'Mon,Tue', 'Fri', 'Mon,Fri', 'Fri,Thu', 'Sun,Sat', 'MON', 'monday', 'Jan,Mar', 'Dec,Nov',
    'Jan,Jan', 'Sept', 'May', 'June,July', 'Mon,Jan', 'Mon,1', 'Jan,5', 'Mon,x', 'Q1', 'Q3,Q4', 'Q4', 'Qtr 1',
    'Quarter 4', 'Q5', 'q2', 'Q1 2026', '1st', '2nd', '3rd', '11th', '1st,3rd', '5 apples', 'Item 9', 'Item 09',
    'Item 1,Item 2,Item 4', 'Item 3,Item 1', 'Item 1,Other 5', 'a1b2', '2026-Q1', 'Item 1,,Item 3', 'v1.9',
    'Week 52', 'A-1', '10%x', '1,1', '3,2,1', '0.1,0.2', '-1', '1,2,3,5', '2,4,8', '10,5', '0,5', 'word,other',
    'Item 1,x', 'Mon,Wed', 'Mon,Thu', 'Mon,Sat', 'Mon,Sun', 'Jan,Apr', 'Jan,May', 'Jan,Jun', 'Jan,Jul', 'Jan,Aug',
    'Jan,Sep', 'Jan,Oct', 'Jan,Nov', 'Jan,Dec', 'Mon,Tue,Thu', 'Mon,Wed,Fri', 'Jan,Apr,Jul', 'Mon,Mon',
    'Mon,Tue,Mon', 'Mon,Tuesday', 'Mon,TUE', 'Q1,Q3', 'Q2,Q1', 'Q1,Q2,Q4', 'Q1,Q1', 'Q0', 'Q9', 'Quarter1', 'Qtr4',
    'QTR 2', 'quarter 3', '1Q', '1Q26', 'Q1-2026', 'Q1/26', 'Q01', 'Q4 x', 'FQ1', 'xQ1', 'Trimester 1', 'T4', 'Q 4',
    'Qtr. 4', '1st,2nd,4th', '4th,3rd', '21st', '111th', '1ST', '1th', '2st', '1st place', 'x 1st', '1st Quarter',
    '4th Quarter', '20 th', '100th', '0th', '1.5 kg', '12abc', '5 apples 3', '007 agent', '5  apples',
    '5 apples,7 apples', '5 apples,7 pears', '5 apples,6', '1-2 x', '-5 apples', '$5 x', '1,5', '5apples', '(5)x',
    '5: x', '5) x', '9 a1', '1/2 x', '2026 plan', '999 x', '0 x', 'Item 1,Item 2,Item 3', 'Item 1,Item 3,Item 6',
    'Item 5,Item 5', 'Item 0', 'Item 1.5', 'Item 010,Item 012', 'Item 99', 'Item 099', 'item 1,Item 2',
    'Item 1,Item  2', 'x 123456789012', 'x 1234567890123456', 'Item 1 ', 'Item1a', 'Item 4294967295', 'Item 65535',
    '''7', '''007', '''7 x', '1E3', 'd46023.25,d46030.75', 'd46023.25,d46023.75', 't.5,t.5', 't0.25,t0.2',
    'd46023,t.5', 'd46052', 'd46052,d46081', 'd46052,d46080', 'd46053,d46081', 'd46051,d46081', 'd46081,d46112',
    'd46142,d46173,d46203', '5,;x,', '5,;3,', '1;', '1;7;a', '1,2;7,a', '5,;6,', '1;d46000', '5,;,', '5;,', '1;a',
    '1;Mon', '1;=1+1', '1;TRUE', '1,2;7,', '1,2;7,8', '1;2;3', 'a;1;2', 'a;1;2;b', '1,3;a,5', '1,3;5,', '5,;1,2',
    '5,,;1,2,3', 'a,1;2,3', '1;Item 1', '1;t.5', '5,;d46000,', '1,;a,', '1Q2026', '4Q26', '3Q 26', '1Q26,2Q26',
    '1Q26,3Q26', '5Q26', '1H26', '2H26', 'D46023.5', 'D46023.5,D46024.5', 'D46023.25,D46023.75', 'D46053.5,D46081.5',
    'D46053.5', 'T.5', 'T1.5', 'T1.5,T2', 'May,Jun', 'May,June', 'Apr,May', 'April,May', 'may', 'MAY',
    'd46053.5,d46081.5', 'x 4294967296', 'x 4294967294', '1st,1st', '2nd,1st', '1st a,2nd b', '5 Apples,7 apples',
    '100 x,90 x', 'Q1 ', ' Q1', 'Q1,Q2 ', 'Quarter 1,Q2', 'Q1,q2', 'Q3,Q2', '1st quarter', '1ST QUARTER', '1st Qtr',
    '1st Q', 'first', 'Mon ,Tue', 'Item1,Item2', 'Mon,,', 'Item 1,,', 'x,', 'a,,,1', 'Item 1', 't.5',
    'd46023,d46030', 'd46023,d46031', 'd46023,d46037', 'd46023,d46033', 'd46037,d46023', 'd46031,d46023',
    'd46023,d46024,d46026', 'd46023,d46026,d46030', '1,,a,3', 'a,1,,3', '1,,3,,9', 'Mon,,Wed', 'd46023,,d46025',
    't.25,,t.5', '1,,3,a', '8,,2', '1,,3;a,b,c', '1,2,;x,y,z', '1,,3;4,,8'
)
$types = [ordered]@{ default = 0; copy = 1; series = 2; days = 5; weekdays = 6; months = 7; years = 8; linear = 9; growth = 10 }
function Put($c, $t) {
    $c.NumberFormat = 'General'
    if ($t -cmatch '^([dDt]|T(?=\d*\.|2$))(\d*\.?\d+)$') {
        $c.Value2 = [double] $Matches[2]
        $c.NumberFormat = switch -CaseSensitive ($Matches[1]) { 'd' { 'yyyy-mm-dd' } 'D' { 'yyyy-mm-dd hh:mm' } 't' { 'hh:mm' } 'T' { '[h]:mm' } }
    } elseif ($t -match '^-?\d+(\.\d+)?$') { $c.Value2 = [double] $t }
    elseif ($t) { $c.Formula = $t }
}
$lines = @(
    '# More of what Excel 365 for Windows fills in, written by tools/oracle/windows/fill-more.ps1:'
    '# down or up, the choice, the cells filled from, and the cells filled, those next to them'
    '# first. Lanes beside each other are parted by semicolons. A cell d46023 is a date'
    '# (yyyy-mm-dd), D46023.5 one with its time, t.5 a time (hh:mm) and T1.5 one in [h]:mm.'
)
$x = Start-OwnExcel -Seconds 520 -PrivateDesktop
try {
    $x.ScreenUpdating = $false
    $s = $x.Workbooks.Add().Sheets.Item(1)
    foreach ($way in 'down', 'up') {
        foreach ($seed in $seeds) {
            $lanes = $seed.Split(';'); $wide = $lanes.Count
            $deep = ($lanes | ForEach-Object { $_.Split(',').Count } | Measure-Object -Maximum).Maximum
            # Texts that count and are in no list are copied by every other choice.
            $kinds = if ($seed -cmatch '(^|[,;])([dDtT]\d|-?\d+(\.\d+)?([,;]|$))|^,|Mon|Tue|Fri|Sat|Jan|Dec|May|^(Q1|1st|Item 1)$') { $types.Keys } else { 'default', 'series' }
            foreach ($kind in $kinds) {
                if ($kind -eq 'weekdays' -and $seed -in 'Fri,Thu', 'Mon,Sat', 'd46052,d46081', 'd46052,d46080', 'd46051,d46081') { continue }
                [void] $s.Cells.Clear()
                $first = if ($way -eq 'up') { 7 } else { 1 }
                for ($l = 0; $l -lt $wide; $l++) {
                    $cells = $lanes[$l].Split(',')
                    for ($i = 0; $i -lt $cells.Count; $i++) { Put $s.Cells.Item($first + $i, $l + 1) $cells[$i] }
                }
                $from = $s.Range($s.Cells.Item($first, 1), $s.Cells.Item($first + $deep - 1, $wide))
                [void] $from.AutoFill($s.Range($s.Cells.Item(1, 1), $s.Cells.Item($deep + 6, $wide)), $types[$kind])
                $rows = if ($way -eq 'up') { 6..1 } else { ($deep + 1)..($deep + 6) }
                $got = for ($l = 1; $l -le $wide; $l++) { ($rows | ForEach-Object { $c = $s.Cells.Item($_, $l); $c.PrefixCharacter + $c.Formula }) -join ',' }
                $lines += "$way|$kind|$seed|$($got -join ';')"
            }
        }
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllText($Out, ($lines -join "`n") + "`n")
"$($lines.Count - 4) fills"
