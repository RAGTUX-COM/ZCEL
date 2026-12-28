# Has a hidden Excel for Windows make old-shapes.xlsx and old-shapes.xls:
# one sheet of pictures, shapes, a group, a connector, links and notes,
# saved in both formats, for crates/zcel_io/tests/xls_drawings.rs.
#
#   pwsh tools/oracle/windows/make-xls-shapes.ps1 [-Out dir]
#   python tools/oracle/windows/scrub.py <dir>/old-shapes.xlsx <dir>/old-shapes.xls
#
# The picture is made here, sixteen by eight pixels of plain colours.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
Add-Type -AssemblyName System.Drawing
$picture = Join-Path ([IO.Path]::GetTempPath()) "zcel-$([guid]::NewGuid()).png"
$bitmap = [Drawing.Bitmap]::new(16, 8)
foreach ($x in 0..15) {
    foreach ($y in 0..7) { $bitmap.SetPixel($x, $y, [Drawing.Color]::FromArgb(17 * $x, 36 * $y, 90)) }
}
$bitmap.Save($picture, [Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()

$x = Start-OwnExcel -Seconds 300
try {
    $x.DisplayAlerts = $false
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    $wb.CheckCompatibility = $false
    $sheet = $wb.Worksheets.Item(1)
    $all = $sheet.Shapes

    $box = $all.AddShape(1, 20, 20, 120, 60); $box.Name = 'box'
    $box.AlternativeText = 'what it shows'
    $text = $box.TextFrame2.TextRange; $text.Text = 'Bold and red'
    $text.Characters(1, 4).Font.Bold = -1
    $text.Characters(10, 3).Font.Fill.ForeColor.RGB = 255
    $round = $all.AddShape(5, 180, 20, 120, 60); $round.Name = 'round'
    $round.Rotation = 30; $round.Adjustments.Item(1) = 0.3
    $round.Fill.ForeColor.RGB = 0x00FF00
    $round.Line.Weight = 3; $round.Line.DashStyle = 4
    $words = $all.AddTextbox(1, 20, 100, 120, 30); $words.Name = 'words'
    $words.TextFrame2.TextRange.Text = 'plain text'
    $fade = $all.AddShape(9, 180, 100, 80, 60); $fade.Name = 'fade'
    $fade.Fill.TwoColorGradient(1, 1)
    $fade.Fill.ForeColor.RGB = 255; $fade.Fill.BackColor.RGB = 0xFF0000
    $lines = $all.AddShape(1, 280, 100, 60, 60); $lines.Name = 'lines'
    $lines.Fill.Patterned(22)
    $glass = $all.AddShape(33, 360, 100, 80, 40); $glass.Name = 'glass'
    $glass.Fill.Transparency = 0.5; $glass.Line.Visible = 0; $glass.Flip(0)
    # A form that shapes had only from Excel 2007 on.
    $pie = $all.AddShape(142, 360, 20, 60, 60); $pie.Name = 'pie'
    $free = $all.BuildFreeform(0, 460, 20)
    $free.AddNodes(0, 0, 520, 40)
    $free.AddNodes(1, 1, 540, 60, 520, 80, 480, 90)
    $free.AddNodes(0, 0, 460, 20)
    $free = $free.ConvertToShape(); $free.Name = 'free'

    $join = $all.AddConnector(2, 0, 0, 10, 10); $join.Name = 'join'
    $join.ConnectorFormat.BeginConnect($box, 4)
    $join.ConnectorFormat.EndConnect($fade, 2)
    $join.Line.EndArrowheadStyle = 2

    $plain = $all.AddPicture($picture, 0, -1, 20, 200, 64, 32); $plain.Name = 'picture'
    $null = $sheet.Hyperlinks.Add($plain, 'https://example.com/picture', '', 'a tip')
    $cut = $all.AddPicture($picture, 0, -1, 120, 200, 64, 32); $cut.Name = 'cut'
    $cut.PictureFormat.CropLeft = 16
    $turned = $all.AddPicture($picture, 0, -1, 220, 200, 64, 32); $turned.Name = 'turned'
    $turned.Rotation = 90
    $oval = $all.AddPicture($picture, 0, -1, 220, 250, 64, 32); $oval.Name = 'oval'
    $oval.AutoShapeType = 9; $oval.Shadow.Type = 21
    $null = $sheet.Hyperlinks.Add($round, '', 'Sheet1!B5')

    $one = $all.AddShape(1, 320, 200, 40, 40); $one.Name = 'one'
    $two = $all.AddPicture($picture, 0, -1, 380, 220, 32, 16); $two.Name = 'two'
    $both = $all.Range(@('one', 'two')).Group(); $both.Name = 'both'

    $hidden = $all.AddShape(17, 460, 200, 40, 40); $hidden.Name = 'hidden'
    $hidden.Visible = 0; $hidden.Placement = 3
    $null = $sheet.Range('B20').AddComment('a note')

    $wb.SaveAs("$Out\old-shapes.xlsx", 51)
    $wb.SaveAs("$Out\old-shapes.xls", 56)
    $wb.Close($false)
} finally {
    Stop-OwnExcel $x
    Remove-Item $picture
}
