# Has a hidden Excel for Windows make wordart.xlsx: the twenty styles of
# the WordArt gallery, letters with every fill, outline and effect zcel
# draws, and every transform, for crates/zcel_io/tests/wordart.rs.
#
#   pwsh tools/oracle/windows/make-wordart.ps1 [-Out dir] [-Pdf dir]
#   python tools/oracle/windows/scrub.py <dir>/wordart.xlsx
#
# With -Pdf each sheet is also exported there as a PDF of one page, which
# leaves the clipboard and the screen alone; measure-wordart.py takes the
# numbers the tests compare with from them. The PDFs themselves stay out
# of the repository.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Pdf
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 600
try {
    # Page setup asks the printer; a network printer may not answer.
    foreach ($port in 0..15) {
        try { $x.ActivePrinter = 'Microsoft Print to PDF on Ne{0:00}:' -f $port; break } catch {}
    }
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    function Page($name) {
        $sheet = if ($name -eq 'Presets') { $wb.Sheets(1) } else { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $sheet.Name = $name
        $p = $sheet.PageSetup
        $p.PaperSize = 1; $p.Zoom = 60
        $p.LeftMargin = 0; $p.RightMargin = 0; $p.TopMargin = 0; $p.BottomMargin = 0
        $p.HeaderMargin = 0; $p.FooterMargin = 0
        $sheet
    }
    # Two squares whose places are known, to find the rest of a page by.
    function Marks {
        foreach ($at in @(2, 2), @(890, 1225)) {
            $b = $sheet.Shapes.AddShape(1, $at[0], $at[1], 8, 8)
            $b.Name = 'mark'; $b.Line.Visible = 0; $b.Fill.ForeColor.RGB = 0
        }
        $script:at = 0
    }
    # ---- The gallery's styles, in its order --------------------------------
    $sheet = Page 'Presets'; Marks
    foreach ($i in 0..19) {
        $w = $sheet.Shapes.AddTextEffect(30 + $i, 'Excel Art', 'Calibri', 54, $(if ($i -in 0, 1, 5, 6) { 0 } else { -1 }), 0, 10 + 310 * ($i % 3), 20 + 102 * [math]::Floor($i / 3))
        $w.Name = "preset $i"
    }

    # Boxes of one size with no fill and no line, three to a row.
    function Box($name, $text = 'Excel Art', $size = 48, $w = 290, $h = 90) {
        $b = $sheet.Shapes.AddShape(1, 10 + 310 * ($script:at % 3), 20 + 102 * [math]::Floor($script:at / 3), $w, $h)
        $script:at++
        $b.Name = $name
        $b.Fill.Visible = 0; $b.Line.Visible = 0
        $t = $b.TextFrame2
        $t.TextRange.Text = $text
        $t.WordWrap = -1
        $f = $t.TextRange.Font
        $f.Name = 'Calibri'; $f.Size = $size; $f.Bold = -1
        $f.Fill.ForeColor.RGB = 0xC07000
        $b
    }
    function Stroke($b, $weight, $rgb = 0x0000FF) {
        $l = $b.TextFrame2.TextRange.Font.Line
        $l.Visible = -1; $l.ForeColor.RGB = $rgb; $l.Weight = [single] $weight
    }
    # Red to blue, so many degrees clockwise from left to right.
    function Grade($font, $angle) {
        $f = $font.Fill
        $f.TwoColorGradient(1, 1); $f.ForeColor.RGB = 0x0000FF; $f.BackColor.RGB = 0xFF0000; $f.GradientAngle = [single] $angle
    }

    # ---- Fills and outlines ------------------------------------------------
    $sheet = Page 'Letters'; Marks
    $b = Box 'plain'
    foreach ($weight in 0.25, 1, 3, 6) { $b = Box "line $weight"; Stroke $b $weight }
    $b = Box 'no fill'; Stroke $b 1.5; $b.TextFrame2.TextRange.Font.Fill.Visible = 0
    $b = Box 'dashed'; Stroke $b 1.5; $b.TextFrame2.TextRange.Font.Line.DashStyle = 4
    $b = Box 'gradient down'; Grade $b.TextFrame2.TextRange.Font 90
    $b = Box 'gradient across'; Grade $b.TextFrame2.TextRange.Font 0
    $b = Box 'gradient aslant'; Grade $b.TextFrame2.TextRange.Font 45
    $b = Box 'gradient lines' "Excel`nArtwork" 30; Grade $b.TextFrame2.TextRange.Font 90
    $b = Box 'gradient lines across' "Excel`nArt" 30; Grade $b.TextFrame2.TextRange.Font 0
    $b = Box 'gradient of one run'; Grade $b.TextFrame2.TextRange.Characters(7, 3).Font 0
    $b = Box 'gradient of two sizes'; $b.TextFrame2.TextRange.Characters(7, 3).Font.Size = 24; Grade $b.TextFrame2.TextRange.Font 90
    $b = Box 'gradient from the middle'; $f = $b.TextFrame2.TextRange.Font.Fill
    $f.TwoColorGradient(7, 1); $f.ForeColor.RGB = 0x0000FF; $f.BackColor.RGB = 0xFF0000
    $b = Box 'gradient centred'; Grade $b.TextFrame2.TextRange.Font 0; $b.TextFrame2.TextRange.ParagraphFormat.Alignment = 2; $b.TextFrame2.VerticalAnchor = 3
    $b = Box 'pattern'; $f = $b.TextFrame2.TextRange.Font.Fill
    $f.Patterned(22); $f.ForeColor.RGB = 0x0000FF; $f.BackColor.RGB = 0x00FFFF
    $b = Box 'half clear'; $b.TextFrame2.TextRange.Font.Fill.Transparency = 0.5; Stroke $b 3
    $b = Box 'clear line'; Stroke $b 4; $b.TextFrame2.TextRange.Font.Line.Transparency = 0.5
    $b = Box 'underlined'; $b.TextFrame2.TextRange.Font.UnderlineStyle = 2; Stroke $b 1.5
    $b = Box 'turned'; Stroke $b 1.5; Grade $b.TextFrame2.TextRange.Font 0; $b.Rotation = 15

    # ---- Effects -----------------------------------------------------------
    $sheet = Page 'Effects'; Marks
    function Shade($b, $x1, $y1, $blur, $clear = 0) {
        $e = $b.TextFrame2.TextRange.Font.Shadow
        $e.Visible = -1; $e.OffsetX = [single] $x1; $e.OffsetY = [single] $y1; $e.Blur = [single] $blur; $e.Transparency = [single] $clear; $e.ForeColor.RGB = 0
    }
    $b = Box 'hard shadow'; Shade $b 4 4 0
    $b = Box 'soft shadow'; Shade $b 3 3 4 0.4
    $b = Box 'shadow no fill'; $b.TextFrame2.TextRange.Font.Fill.Visible = 0; Stroke $b 1.5; Shade $b 4 4 0
    foreach ($radius in 5, 11, 18) {
        $b = Box "glow $radius"; $g = $b.TextFrame2.TextRange.Font.Glow
        $g.Radius = [single] $radius; $g.Color.RGB = 0x00C0FF; $g.Transparency = [single] 0.4
    }
    foreach ($kind in 1, 5, 9) { $b = Box "reflection $kind"; $b.TextFrame2.TextRange.Font.Reflection.Type = $kind }
    $b = Box 'reflection lines' "Excel`nArtwork" 30; $b.TextFrame2.TextRange.Font.Reflection.Type = 3
    $b = Box 'inner shadow'; Shade $b 1 1 0; $b.TextFrame2.TextRange.Font.Fill.ForeColor.RGB = 0xFFFF
    $b = Box 'two effects'; Shade $b 4 4 2 0.3; $g = $b.TextFrame2.TextRange.Font.Glow; $g.Radius = 8; $g.Color.RGB = 0x00C0FF
    $b = Box 'turned shadow'; Shade $b 6 0 0; $b.Rotation = 15
    $b = Box 'shape shadow'; $b.Shadow.Visible = -1; $b.Shadow.OffsetX = 4; $b.Shadow.OffsetY = 4; $b.Shadow.Blur = 0; $b.Shadow.Transparency = 0; $b.Shadow.ForeColor.RGB = 0
    $b = Box 'shadow of one run'; $e = $b.TextFrame2.TextRange.Characters(7, 3).Font.Shadow; $e.Visible = -1; $e.OffsetX = 4; $e.OffsetY = 4; $e.Blur = 0; $e.Transparency = 0; $e.ForeColor.RGB = 0
    $b = Box 'perspective shadow'; Shade $b 0 0 0
    $b = Box 'reflection deep' 'Egypt'; $b.TextFrame2.TextRange.Font.Reflection.Type = 1
    $b = Box 'reflection of one run' 'Egypt Art'; $b.TextFrame2.TextRange.Characters(7, 3).Font.Reflection.Type = 1
    $b = Box 'wide shadow of one run'; $e = $b.TextFrame2.TextRange.Characters(7, 3).Font.Shadow; $e.Visible = -1; $e.OffsetX = 4; $e.ForeColor.RGB = 0
    $b = Box 'wide shadow'; Shade $b 0 0 0
    $b = Box 'lined glow'; Stroke $b 3; $g = $b.TextFrame2.TextRange.Font.Glow; $g.Radius = 8; $g.Color.RGB = 0x00C0FF

    # ---- Transforms: `prst` or `prst adjustment...`, put in below ----------
    $sheet = Page 'Transforms'; Marks
    foreach ($name in 'textPlain', 'textStop', 'textTriangle', 'textTriangleInverted', 'textChevron', 'textChevronInverted',
        'textRingInside', 'textRingOutside', 'textArchUpPour', 'textArchDownPour', 'textCirclePour', 'textButtonPour',
        'textCurveUp', 'textCurveDown', 'textCanUp', 'textCanDown', 'textWave1', 'textWave2', 'textDoubleWave1', 'textWave4',
        'textInflate', 'textDeflate', 'textInflateBottom', 'textDeflateBottom', 'textInflateTop', 'textDeflateTop',
        'textDeflateInflate', 'textDeflateInflateDeflate', 'textFadeRight', 'textFadeLeft', 'textFadeUp', 'textFadeDown',
        'textSlantUp', 'textSlantDown', 'textCascadeUp', 'textCascadeDown') { $b = Box $name }
    $sheet = Page 'More transforms'; Marks
    foreach ($name in 'textArchUp', 'textArchDown', 'textCircle', 'textButton') { $b = Box $name; $b = Box "$name small" 'Excel Art' 18 }
    foreach ($name in 'textArchUp', 'textCircle', 'textWave1', 'textInflate') { $b = Box "$name square" 'Excel Art' 18 90 90 }
    foreach ($name in 'textButton', 'textArchUp', 'textWave1', 'textDeflate', 'textChevron', 'textSlantUp') { $b = Box "$name lines" "Excel`nArtwork" 24 }
    foreach ($name in 'textSlantUp adj=20000', 'textWave1 adj1=5000 adj2=8000', 'textInflate adj=5000', 'textArchUp adj=12600000', 'textFadeUp adj=20000') { $b = Box $name 'Excel Art' 24 }
    foreach ($name in 'textDeflate', 'textArchUp') { $b = Box "$name styled" 'Excel Art' 30; Stroke $b 1.5; Grade $b.TextFrame2.TextRange.Font 0; Shade $b 4 4 0; $b.TextFrame2.TextRange.ParagraphFormat.Alignment = 2; $b.TextFrame2.VerticalAnchor = 3 }
    $b = Box 'textWave1 turned' 'Excel Art' 30; $b.Rotation = 15
    $sheet = Page 'Transforms of lines'; Marks
    foreach ($font in 'Arial', 'Times New Roman', 'Segoe UI') { $b = Box "textArchUp $font" 'Excel Art' 24; $b.TextFrame2.TextRange.Font.Name = $font }
    $b = Box 'textWave1 long' 'Excel Art that is far too long to go on one line of its shape' 24
    $b = Box 'textArchUp long' 'Excel Art that is far too long to go on one line of its shape' 24
    $b = Box 'textArchUp three' "One`nTwo`nThree" 18
    $b = Box 'textButton three' "One`nTwo`nThree" 18
    $b = Box 'textButtonPour three' "One`nTwo`nThree" 18
    $b = Box 'textButtonPour four' "One`nTwo`nThree`nFour" 12
    $b = Box 'textDeflateInflate two' "One`nTwo" 18
    $b = Box 'textDeflateInflate three' "One`nTwo`nThree" 18
    $b = Box 'textDeflateInflateDeflate three' "One`nTwo`nThree" 18
    $b = Box 'textWave1 centred' "Excel`nArtwork" 18; $b.TextFrame2.TextRange.ParagraphFormat.Alignment = 2
    $b = Box 'textArchUp right' 'Excel Art' 18; $b.TextFrame2.TextRange.ParagraphFormat.Alignment = 3
    $b = Box 'textArchDown lines' "Excel`nArtwork" 18
    $b = Box 'textInflate underlined' 'Excel Art' 24; $b.TextFrame2.TextRange.Font.UnderlineStyle = 2
    $b = Box 'textInflate two sizes' 'Excel Art' 24; $b.TextFrame2.TextRange.Characters(7, 3).Font.Size = 12
    $b = Box 'textArchUp two sizes' 'Excel Art' 24; $b.TextFrame2.TextRange.Characters(7, 3).Font.Size = 12
    $b = Box 'textArchUp middle' 'Excel Art' 18; $b.TextFrame2.VerticalAnchor = 3
    $file = Join-Path $Out 'wordart.xlsx'
    $wb.SaveAs($file, 51)
    $wb.Close($false)

    # What the object model has no word for is written into the file, which
    # Excel then opens and saves itself.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::Open($file, 'Update')
    try {
        foreach ($entry in @($zip.Entries | Where-Object FullName -Match 'drawings/drawing\d+\.xml$')) {
            $reader = [IO.StreamReader]::new($entry.Open()); $xml = $reader.ReadToEnd(); $reader.Close()
            $new = [regex]::Replace($xml, '(?s)(<xdr:cNvPr id="\d+" name="(text\w+)([^"]*)"(?:(?!</xdr:sp>).)*?<a:bodyPr[^>]*?)(/>|>(.*?)</a:bodyPr>)', {
                    param($m)
                    $guides = [regex]::Matches($m.Groups[3].Value, '(adj\d?)=(-?\d+)') | ForEach-Object { "<a:gd name=`"$($_.Groups[1].Value)`" fmla=`"val $($_.Groups[2].Value)`"/>" }
                    "$($m.Groups[1].Value)><a:prstTxWarp prst=`"$($m.Groups[2].Value)`"><a:avLst>$($guides -join '')</a:avLst></a:prstTxWarp></a:bodyPr>"
                })
            $effect = '(?s)(name="{0}"(?:(?!</xdr:sp>).)*?)(<a:effectLst>.*?</a:effectLst>)'
            $new = [regex]::new($effect -f 'inner shadow').Replace($new, '$1<a:effectLst><a:innerShdw blurRad="50800" dist="50800" dir="2700000"><a:srgbClr val="000000"><a:alpha val="70000"/></a:srgbClr></a:innerShdw></a:effectLst>', 1)
            $new = [regex]::new($effect -f 'perspective shadow').Replace($new, '$1<a:effectLst><a:outerShdw blurRad="0" dist="0" dir="0" sy="50000" kx="-1800000" algn="bl" rotWithShape="0"><a:srgbClr val="808080"/></a:outerShdw></a:effectLst>', 1)
            foreach ($name in 'wide shadow', 'wide shadow of one run') {
                $new = [regex]::new($effect -f $name).Replace($new, '$1<a:effectLst><a:outerShdw blurRad="0" dist="0" dir="0" sx="150000" algn="tl" rotWithShape="0"><a:srgbClr val="808080"/></a:outerShdw></a:effectLst>', 1)
            }
            if ($new -ne $xml) {
                $path = $entry.FullName; $entry.Delete()
                $writer = [IO.StreamWriter]::new($zip.CreateEntry($path).Open(), [Text.UTF8Encoding]::new($false)); $writer.Write($new); $writer.Close()
            }
        }
    } finally { $zip.Dispose() }
    $wb = $x.Workbooks.Open($file)
    $wb.RemovePersonalInformation = $true
    if ($Pdf) {
        $Pdf = [IO.Path]::GetFullPath($Pdf)
        New-Item -ItemType Directory -Force $Pdf | Out-Null
        foreach ($s in $wb.Sheets) { $s.ExportAsFixedFormat(0, "$Pdf\$($s.Name).pdf") }
    }
    $wb.Save()
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
