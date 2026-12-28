# Has Excel for Windows make linked-pictures.xlsx: pictures of cells that
# follow them, as the Camera and Paste > Linked Picture make them, one of
# cells of its own sheet, one of a named range of another sheet. Prints
# what Excel makes of the formula and the size as the cells change, which
# crates/zcel/src/state/linked_pictures.rs follows. With -Check it opens
# workbooks zcel wrote instead and prints the pictures they have.
#
#   pwsh tools/oracle/windows/make-linked-pictures.ps1 [-Out dir] [-Check file,...]
#
# Excel stays hidden. A picture put in from a file is given the formula: a
# copy to paste would take the clipboard.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle", [string[]] $Check = @())
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$dot = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\examples\data\dot.png")

function Show([string] $what, $picture) {
    $size = '{0:0.##} x {1:0.##}' -f $picture.Width, $picture.Height
    "$what | $($picture.Name) | $($picture.Formula) | $size | follows $($picture.Placement)"
}

$x = Start-OwnExcel -Seconds 180
try {
    foreach ($file in $Check) {
        $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($file), 0)
        foreach ($s in $wb.Worksheets) {
            for ($i = 1; $i -le $s.Pictures().Count; $i++) { Show "$($wb.Name) $($s.Name)" $s.Pictures($i) }
        }
        $wb.Close($false)
    }
    if ($Check) { return }
    $wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
    $s = $wb.Sheets(1); $s.Name = 'Data'
    $t = $wb.Sheets.Add([Type]::Missing, $s); $t.Name = 'Show it'
    $s.Range('A1').Value2 = 'Name'; $s.Range('B1').Value2 = 'Sum'
    $s.Range('A2').Value2 = 'one'; $s.Range('B2').Value2 = 12.5; $s.Range('B3').Formula = '=B2*2'
    $s.Range('A1:B1').Interior.Color = 0x00FFFF; $s.Range('A1:B3').Borders.LineStyle = 1
    $null = $wb.Names.Add('Block', '=Data!$A$1:$B$2')
    foreach ($sheet in $s, $t) { $null = $sheet.Shapes.AddPicture($dot, 0, -1, 250, 20, 40, 20) }
    $p = $s.Pictures(1); $q = $t.Pictures(1)
    $p.Formula = '=$A$1:$B$3'; $q.Formula = '=Block'
    $wb.SaveAs("$Out\linked-pictures.xlsx", 51)
    Show 'made' $p; Show 'made' $q
    $null = $s.Rows(1).Insert(); Show 'row 1 put in' $p
    $null = $s.Columns(1).Insert(); Show 'column A put in' $p
    $q.Formula = '=Data!$B$2:$C$4'; $s.Name = 'Other one'; Show 'sheet renamed' $q
    $s.Rows(3).RowHeight = 60; Show 'row 3 made 60 high' $p
    $p.Width = 300; $s.Rows(3).RowHeight = 30; Show 'sized by hand, then row 3 made 30 high' $p
    $null = $s.Rows('2:4').Delete(); Show 'its rows deleted' $p
    $wb.Close($false)
    'linked-pictures.xlsx'
} finally {
    Stop-OwnExcel $x
}
