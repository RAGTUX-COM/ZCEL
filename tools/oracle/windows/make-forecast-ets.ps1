# Has Excel for Windows make forecast-ets.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): FORECAST.ETS and
# its companions over a series whose season Excel finds by itself, read
# straight, through a name, inside other functions, spilled and entered
# over a block, and over a timeline without a constant step. zcel cannot
# work all of them out, and must show and save what Excel stored. Scrub
# the file with scrub.py before committing.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$path = [IO.Path]::GetFullPath("$Out\forecast-ets.xlsx")
$x = Start-OwnExcel -Seconds 300
try {
    $b = $x.Workbooks.Add()
    while($b.Sheets.Count -gt 1){$b.Sheets(2).Delete()}
    $s=$b.Sheets(1); $s.Name='Sales'
    $s.Range('A1:B1').Value2=[object[]]('Month','Sales')
    $v=112,118,132,129,121,135,148,148,136,119,104,118,115,126,141,135,125,149,170,170,158,133,114,140,145,150,178,163,172,178,199,199,184,162,146,166,171,180,193,181,183,218,230,242,209,191,172,194
    for($i=0;$i -lt $v.Count;$i++){ $s.Cells($i+2,1).Formula="=DATE(2020,$($i+1),1)"; $s.Cells($i+2,2).Value2=[double]$v[$i]}
    [void]$s.Range('A2:A49').Copy(); [void]$s.Range('A2:A49').PasteSpecial(-4163); $s.Range('A2:A49').NumberFormat='yyyy-mm-dd'
    $f=@{
        D2='=FORECAST.ETS(DATE(2024,1,1),B2:B49,A2:A49)'
        D3='=FORECAST.ETS.CONFINT(DATE(2024,1,1),B2:B49,A2:A49)'
        D4='=FORECAST.ETS.SEASONALITY(B2:B49,A2:A49)'
        D5='=FORECAST.ETS.STAT(B2:B49,A2:A49,1)'
        D6='=IFERROR(FORECAST.ETS(DATE(2024,1,1),B2:B49,A2:A49),0)'
        D7='=D2*2'
        D8='=FORECAST.ETS(DATE(2024,1,1),B2:B49,A2:A49,12)'
        D9='=ROUND(NextSales,1)'
        D10='=IF(D2>0,FORECAST.ETS(D2+45000,B2:B49,A2:A49),0)'
    }
    [void]$b.Names.Add('NextSales','=FORECAST.ETS(DATE(2024,2,1),Sales!$B$2:$B$49,Sales!$A$2:$A$49)')
    foreach($k in $f.Keys){$s.Range($k).Formula2=$f[$k]}
    $s.Range('F2').Formula2='=FORECAST.ETS(DATE(2024,{1;2;3},1),B2:B49,A2:A49)'
    $s.Range('G2:G4').FormulaArray='=FORECAST.ETS(A2:A4,B2:B49,A2:A49)'
    $s.Range('H2').Formula2='=SUM(F2#)'
    $u=$b.Sheets.Add([Type]::Missing,$s); $u.Name='Uneven'
    $u.Range('A1:B1').Value2=[object[]]('Day','Value')
    $d=1,2,3,4,5,6,7.5,8,9,10,11,12
    for($i=0;$i -lt 12;$i++){$u.Cells($i+2,1).Value2=[double](45000+$d[$i]);$u.Cells($i+2,2).Value2=[double](10+3*$i+($i%3))}
    $u.Range('D2').Formula2='=FORECAST.ETS(45014,B2:B13,A2:A13,0)'
    $u.Range('D3').Formula2='=FORECAST.ETS.CONFINT(45014,B2:B13,A2:A13,0.9,0)'
    $u.Range('D4').Formula2='=FORECAST.ETS.STAT(B2:B13,A2:A13,8,0)'
    $x.Calculate()
    foreach($s2 in $b.Sheets){foreach($c in $s2.UsedRange.Cells){if($c.HasFormula){"$($s2.Name)`t$($c.Address(0,0))`t$($c.Formula2)`t$(Format-OracleValue $c.Value2)"}}}
    $s.Activate(); $s.Range('A1').Select()|Out-Null
    if (Test-Path $path) { Remove-Item $path }
    $b.SaveAs($path, 51)
} finally { Stop-OwnExcel $x }
