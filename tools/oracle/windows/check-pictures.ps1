# Opens a workbook zcel wrote pictures in and says what Excel reads of each
# whose name begins with "made": how it is turned and flipped, its crop in
# points, and its effects. Then the cells that hold pictures.
#
#   ZCEL_ORACLE_DIR=<dir> cargo test -p zcel_io --test pictures -- --ignored write_files_for_excel
#   pwsh tools/oracle/windows/check-pictures.ps1 <dir>\made-pictures.xlsx   (and made-smartart.xlsx)
param([Parameter(Mandatory)][string] $File)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
try {
    # Opened as it is: a file Excel had to repair would not open here.
    $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($File), 0, $true)
    foreach ($s in $wb.Worksheets) {
        foreach ($p in $s.Shapes) {
            if (-not $p.Name.StartsWith('made')) { continue }
            if ($p.HasSmartArt) {
                $said = foreach ($n in $p.SmartArt.AllNodes) { $n.TextFrame2.TextRange.Text }
                '{0}!{1}: a diagram, {2}: {3}' -f $s.Name, $p.Name, $p.SmartArt.Layout.Name, ($said -join ', ')
                continue
            }
            $f = $p.PictureFormat
            $w = $f.Crop.PictureWidth; $h = $f.Crop.PictureHeight
            $share = ($f.CropLeft, $f.CropTop, $f.CropRight, $f.CropBottom)
            '{0}: type {1}, form {2}, turned {3:n1}, flipped {4}, image {5:n1} by {6:n1}, crop {7}, bright {8:n2}, contrast {9:n2}, kind {10}, shadow {11}, reflection {12}, soft {13:n1}, line {14}' -f `
                $p.Name, $p.Type, $p.AutoShapeType, $p.Rotation, $p.HorizontalFlip, $w, $h,
                (($share | ForEach-Object { '{0:n1}' -f $_ }) -join ' '), $f.Brightness, $f.Contrast, $f.ColorType,
                $p.Shadow.Visible, $p.Reflection.Type, $p.SoftEdge.Radius, $p.Line.Visible
        }
    }
    foreach ($s in $wb.Worksheets) {
        foreach ($c in $s.UsedRange.Cells) {
            if ($c.HasRichDataType) { '{0}!{1}: a picture in the cell, "{2}"' -f $s.Name, $c.Address($false, $false), $c.Formula }
        }
    }
    # Excel's object model does not say what a sheet's background is, so
    # it is read from the copy Excel saves.
    $copy = Join-Path ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($File))) 'saved-by-excel.xlsx'
    $wb.SaveCopyAs($copy)
    $zip = [IO.Compression.ZipFile]::OpenRead($copy)
    foreach ($e in $zip.Entries | Where-Object FullName -Like 'xl/worksheets/*.xml') {
        $reader = [IO.StreamReader]::new($e.Open())
        if ($reader.ReadToEnd() -match '<picture ') { "$($e.FullName): a background" }
        $reader.Dispose()
    }
    $zip.Dispose()
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
