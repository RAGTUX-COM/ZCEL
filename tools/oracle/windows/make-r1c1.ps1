# Has Excel for Windows write formulas in both reference styles and
# records them in crates/zcel_core/tests/excel-oracle/r1c1.txt, which the
# test `r1c1_matches_excel` (crates/zcel_core/tests/excel_calc.rs) reads.
#
#     pwsh tools/oracle/windows/make-r1c1.ps1
#
# Each formula is entered in A1 style in each of a few cells and read
# back both ways (Range.Formula2 and Range.Formula2R1C1); then the R1C1
# text is entered in a cell of another sheet position and read back in
# A1, to see that it reads to the same formula. A line is
#
#     cell <tab> formula in A1 as Excel shows it <tab> the same in R1C1
#
# and the lines after `typed` hold R1C1 text as a person may type it
# (lower case, signs, a reference past the edge of the sheet), with the
# A1 formula Excel made of it:
#
#     cell <tab> A1 formula <tab> R1C1 as typed
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\r1c1.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$formulas = @(
    '=A1', '=$A$1', '=$A1', '=A$1', '=C5', '=D7+B3', '=A1+$B$2*C$3-$D4',
    '=SUM(A1:B2)', '=SUM($A$1:$B$2)', '=SUM(A$1:$B2)', '=SUM(C5:C5)', '=SUM(C1:C10)', '=SUM(A5:Z5)',
    '=SUM(A:A)', '=SUM($A:$A)', '=SUM(A:C)', '=SUM($B:$D)', '=SUM(C:C)', '=SUM($A:C)', '=SUM(B:$D)',
    '=SUM(1:1)', '=SUM($1:$1)', '=SUM(2:4)', '=SUM($2:$4)', '=SUM(5:5)', '=SUM($1:4)',
    '=SUM(A1:B2,D4,$E$5:F6)', '=SUM(A1:B3 B2:C5)', '=SUM((A1,B2))', '=A1:A3', '=@A1:A3', '=A1#', '=SUM($A$1#)',
    '=Data!A1', '=Data!$A$1:B2', '=SUM(Data!A:A)', '=SUM(Data!1:2)', "='My Sheet'!A1+'My Sheet'!`$B`$2", "='R1C1'!C3", '=SUM(Data:Last!A1)', '=SUM(Data:Last!A1:B2)',
    '=Rate*A1', '=SUM(Total)', '=Data!Local+1', '=RC1+R1', '=Col+Rowx',
    '=SUM(Sales[Qty])', '=Sales[@Qty]*2', '=SUM(Sales[[#Headers],[Qty]:[Price]])', '=SUM(Sales[[#This Row],[Qty]:[Price]])', '=COUNTA(Sales[#All])',
    '=IF(A1>0,"R1C1 A1",B1)', '=A1&"C"&$B2', '=LEFT("RC[1]",2)&C3', '=IFERROR(A1/B1,"")',
    '=VLOOKUP(A1,$C$1:$D$10,2,FALSE)', '=INDEX(A:B,ROW(),2)', '=OFFSET(A1,1,1)', '=INDIRECT("A1")', '=INDIRECT("R1C1",FALSE)',
    '=LET(x,A1,y,B1,x+y)', '=LAMBDA(r,c,r*c)(A1,B1)', '=SUM(A1:INDEX(B:B,3))', '=A1:B2 B2:C3', '=-A1^2%', '={1,2;3,4}*A1',
    '=COUNTIF(A1:A10,">"&C1)', '=SUMPRODUCT((A1:A3)*(B1:B3))', '=LOG10(A1)+ATAN2(B1,C1)+DAYS360(A1,B1)', '=XFD1048576', '=$XFD$1048576', '=A1048576+XFD1',
    '=A1 + B1', '=SUM( A1 , B1 )', '=TRUE+Rxy', '=1E+5+A1', '=#REF!+A1', '=IF(#N/A=A1,1,2)'
)
$cells = @('A1', 'C5', 'J10', 'XFD1048576')
$typed = @(
    @('C5', '=r[-1]c'), @('C5', '=R[+1]C[+1]'), @('C5', '=rc[-1]+Rc1'), @('C5', '=R[-10]C'), @('C5', '=RC[-5]'),
    @('C5', '=R[1048575]C'), @('C5', '=SUM(R:R[1])'), @('C5', '=SUM(C)'), @('C5', '=SUM(c1:c[2])'), @('C5', '=R1C1:R[2]C[2]'),
    @('C5', '=SUM(R1)'), @('C5', '=R[0]C[0]+1'), @('C5', '=R2C2:RC'), @('A1', '=R[-1]C[-1]'), @('A1', '=SUM(R[-2]:R[-1])')
)

$x = Start-OwnExcel -Seconds 600
$lines = [Collections.Generic.List[string]]::new()
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-r1c1.ps1")
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Sheet1'
    foreach ($n in 'Data', 'My Sheet', 'R1C1', 'Last') {
        $n2 = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $n2.Name = $n
    }
    [void] $wb.Names.Add('Rate', '=Data!$B$1')
    [void] $wb.Names.Add('Total', '=Data!$A$1:$A$3')
    [void] $wb.Names.Add('Col', '=Data!$C$1')
    [void] $wb.Names.Add('Rowx', '=Data!$C$2')
    [void] $wb.Names.Add('Rxy', '=Data!$C$3')
    [void] $wb.Sheets('Data').Names.Add('Local', '=Data!$D$1')
    $d = $wb.Sheets('Data')
    $d.Range('F1').Value2 = 'Item'; $d.Range('G1').Value2 = 'Qty'; $d.Range('H1').Value2 = 'Price'
    $d.Range('F2').Value2 = 'a'; $d.Range('G2').Value2 = 1; $d.Range('H2').Value2 = 2
    $t = $d.ListObjects.Add(1, $d.Range('F1:H2'), [Type]::Missing, 1); $t.Name = 'Sales'
    $s.Activate()
    $x.Calculation = -4135
    foreach ($f in $formulas) {
        foreach ($c in $cells) {
            $cell = $s.Range($c)
            try { $cell.Formula2 = $f } catch { $lines.Add("# $c refused $f"); continue }
            $a1 = [string] $cell.Formula2
            $r = [string] $cell.Formula2R1C1
            $lines.Add("$c`t$a1`t$r")
            $cell.Clear() | Out-Null
        }
    }
    $lines.Add('typed')
    foreach ($pair in $typed) {
        $cell = $s.Range($pair[0])
        try { $cell.Formula2R1C1 = $pair[1] } catch { $lines.Add("# $($pair[0]) refused $($pair[1])"); continue }
        $lines.Add("$($pair[0])`t$([string] $cell.Formula2)`t$($pair[1])")
        $cell.Clear() | Out-Null
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
