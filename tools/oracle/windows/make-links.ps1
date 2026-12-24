# Excel makes a linked pair of workbooks and does to it what the Workbook
# Links pane does: updates it from the source, changes the source, breaks
# the link. Writes the workbooks into -Out and says what each cell of the
# linked one holds after each step. What goes into the repository is in
# -Out's `fixtures` folder, whose sources are those of links-updated.xlsx.
#
#     pwsh tools/oracle/windows/make-links.ps1 -Out C:\zcel-fixtures\links
#
# A link's target holds the folder of its source, so the pair is made in a
# folder that names nobody. Run scrub.py on what goes into the repository,
# and remove the folder afterwards.
param([string] $Out = 'C:\zcel-fixtures\links')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/own-excel.ps1"
if ($Out -match '\\Users\\') { throw 'make the pair outside the users'' folders: its paths go into the files' }
[void] (New-Item -ItemType Directory -Force $Out, "$Out\sub")
$xlsx = 51

function Save-Clean($book, $path) {
    $book.RemovePersonalInformation = $true
    if (Test-Path $path) { Remove-Item $path }
    $book.SaveAs($path, $xlsx)
}

function Show-Cells($book, $title) {
    "== $title"
    foreach ($s in @($book.Worksheets)) {
        foreach ($c in @($s.UsedRange.Cells)) {
            if ($c.HasFormula) { "$($s.Name)!$($c.Address($false, $false))`t$($c.Formula2)`t$(Format-OracleValue $c.Value2)`t$($c.Text)" }
            elseif ($null -ne $c.Value2) { "$($s.Name)!$($c.Address($false, $false))`t-`t$(Format-OracleValue $c.Value2)`t$($c.Text)" }
        }
    }
    foreach ($n in @($book.Names)) { "name $($n.Name)`t$($n.RefersTo)" }
    $links = $book.LinkSources(1)
    if ($null -eq $links) { 'links none' } else { foreach ($l in $links) { "link $l status $($book.LinkInfo($l, 3, 1))" } }
    "UpdateLinks $($book.UpdateLinks)"
}

function New-Source($x, $path, [double] $scale) {
    $b = $x.Workbooks.Add()
    $s = $b.Worksheets.Item(1); $s.Name = 'Sheet1'
    $i = 1
    foreach ($v in "$(1.5 * $scale)", "$(20 * $scale)", '=A1*A2', 'hello', 'TRUE', '=1/0', '=NA()') { $s.Cells.Item($i, 1).Formula = $v; $i++ }
    $s.Range('A9').Formula = '2026-03-04'
    foreach ($r in 1..4) { $s.Cells.Item($r, 3).Formula = "k$r"; $s.Cells.Item($r, 4).Formula = "$($r * 10 * $scale)" }
    $t = $b.Worksheets.Add([Type]::Missing, $s); $t.Name = "My Data's"
    $t.Range('B2').Formula = "$(7 * $scale)"
    [void] $b.Names.Add('Rate', "=Sheet1!`$A`$1")
    [void] $b.Names.Add('Pair', "=Sheet1!`$A`$1:`$A`$2")
    Save-Clean $b $path
    $b
}

$x = Start-OwnExcel -Seconds 280
try {
    $src = New-Source $x "$Out\Source.xlsx" 1
    $other = New-Source $x "$Out\sub\Other one.xlsx" 3
    $book = $x.Workbooks.Add()
    $s = $book.Worksheets.Item(1); $s.Name = 'Links'
    $formulas = @(
        '=[Source.xlsx]Sheet1!A1', '=[Source.xlsx]Sheet1!A2*2', '=[Source.xlsx]Sheet1!A3', '=[Source.xlsx]Sheet1!A4',
        '=[Source.xlsx]Sheet1!A5', '=[Source.xlsx]Sheet1!A6', '=[Source.xlsx]Sheet1!A7', '=[Source.xlsx]Sheet1!A8',
        '=[Source.xlsx]Sheet1!A9', '=SUM([Source.xlsx]Sheet1!A1:A3)', '=VLOOKUP("k3",[Source.xlsx]Sheet1!$C$1:$D$4,2,FALSE)',
        '=''[Source.xlsx]My Data''''s''!B2', '=Source.xlsx!Rate', '=SUM(Source.xlsx!Pair)',
        '=SUMIF([Source.xlsx]Sheet1!$C$1:$C$4,"k2",[Source.xlsx]Sheet1!$D$1:$D$4)', '=SUM([Source.xlsx]Sheet1!D:D)',
        '=''[Other one.xlsx]Sheet1''!A1', '=COUNTA([Source.xlsx]Sheet1!A1:A9)', '=ROWS([Source.xlsx]Sheet1!A1:A9)',
        '=[Source.xlsx]Sheet1!A1+''[Other one.xlsx]Sheet1''!A2')
    $i = 1
    foreach ($f in $formulas) { $s.Cells.Item($i, 1).Formula2 = $f; $i++ }
    $s.Range('C1').Formula2 = '=[Source.xlsx]Sheet1!C1:D4'
    [void] $book.Names.Add('FarAway', '=[Source.xlsx]Sheet1!$A$2')
    Show-Cells $book 'both open'
    $src.Close($false); $other.Close($false)
    Show-Cells $book 'sources closed'
    Save-Clean $book "$Out\links-src.xlsx"
    # A reference typed by its path to a workbook that is not open.
    $s.Range('H1').Formula2 = "='$Out\sub\[Other one.xlsx]Sheet1'!D2"
    $s.Range('H2').Formula2 = "=SUM('$Out\sub\[Other one.xlsx]Sheet1'!D1:D4)"
    Show-Cells $book 'typed by path'
    Save-Clean $book "$Out\links-typed.xlsx"
    $book.Close($false)

    # The sources change while nobody looks.
    (New-Source $x "$Out\Source.xlsx" 2).Close($false)
    $b = $x.Workbooks.Open("$Out\links-src.xlsx", 0)
    Show-Cells $b 'opened without updating'
    $b.Close($false)
    $b = $x.Workbooks.Open("$Out\links-src.xlsx", 3)
    Show-Cells $b 'opened, updated'
    Save-Clean $b "$Out\links-updated.xlsx"
    # Change Source.
    Copy-Item "$Out\sub\Other one.xlsx" "$Out\Changed.xlsx"
    $b.ChangeLink("$Out\Source.xlsx", "$Out\Changed.xlsx", 1)
    Show-Cells $b 'source changed'
    Save-Clean $b "$Out\links-changed.xlsx"
    $b.BreakLink("$Out\Changed.xlsx", 1)
    Show-Cells $b 'link broken'
    Save-Clean $b "$Out\links-broken.xlsx"
    $b.Close($false)

    $keep = "$Out\fixtures"
    [void] (New-Item -ItemType Directory -Force "$keep\sub")
    Copy-Item "$Out\Source.xlsx", "$Out\Changed.xlsx" $keep
    foreach ($f in 'src', 'updated', 'changed', 'broken') { Copy-Item "$Out\links-$f.xlsx" $keep }
    Copy-Item "$Out\sub\Other one.xlsx" "$keep\sub"

    # A source that is gone, and one that lost a sheet.
    Remove-Item "$Out\sub\Other one.xlsx"
    $w = $x.Workbooks.Open("$Out\Source.xlsx"); $w.Worksheets.Item(2).Delete(); $w.Save(); $w.Close($false)
    $b = $x.Workbooks.Open("$Out\links-src.xlsx", 0)
    foreach ($l in @($b.LinkSources(1))) { try { $b.UpdateLink($l, 1); "updated $l" } catch { "UpdateLink $l failed: $($_.Exception.Message)" } }
    Show-Cells $b 'sheet and source gone'
    Save-Clean $b "$Out\links-gone.xlsx"
}
finally { Stop-OwnExcel $x }
