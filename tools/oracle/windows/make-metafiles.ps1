# Makes the metafiles of crates/zcel_io/tests/fixtures/metafiles and what
# Excel draws of them.
#
#   pwsh tools/oracle/windows/make-metafiles.ps1 [-Out dir] [-Images dir]
#
# metafile-scenes.cs draws the scenes through GDI and GDI+ into .emf and
# .wmf files. A hidden Excel of its own then puts each file of the folder in
# an empty chart and exports that, 1260 by 945 dots, which leaves the
# clipboard alone. What is kept beside a file is that image as text
# (NAME.txt): the mean colour of every 9 by 9 dots. Nothing is in it but
# what the scene drew.
#
# -Images keeps the whole images in a folder outside the repository:
# NAME.excel.png, and NAME.gdi.png as GDI plays the file.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles",
    [string] $Images
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
[void] (New-Item -ItemType Directory -Force $Out)
if ($Images) { $Images = [IO.Path]::GetFullPath($Images); [void] (New-Item -ItemType Directory -Force $Images) }
Add-Type -Path "$PSScriptRoot\metafile-scenes.cs" -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.Core, System.Private.Windows.GdiPlus, System.Collections, System.Runtime.InteropServices, System.Console, System.Linq -IgnoreWarnings -WarningAction SilentlyContinue
$all = [ZcelOracle.Metafiles]::All()
foreach ($name in $all.Keys) {
    [IO.File]::WriteAllBytes("$Out\$name", $all[$name])
}
$files = Get-ChildItem $Out -File | Where-Object Extension -In '.emf', '.wmf'
$temp = Join-Path ([IO.Path]::GetTempPath()) "zcel-metafiles-$PID"
[void] (New-Item -ItemType Directory $temp)
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300
try {
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    foreach ($file in $files) {
        # 720 by 540 dots at 96 to the inch.
        $frame = $s.ChartObjects().Add(0, 0, 540, 405)
        $chart = $frame.Chart
        $chart.ChartArea.Format.Line.Visible = 0
        [void] $chart.Shapes.AddPicture($file.FullName, 0, -1, 0, 0, 540, 405)
        $png = "$temp\$($file.BaseName).excel.png"
        [void] $chart.Export($png, 'PNG')
        [void] $frame.Delete()
        $page = [Drawing.Bitmap]::new($png)
        [IO.File]::WriteAllText("$Out\$($file.BaseName).txt", [ZcelOracle.Metafiles]::Grid($page, 9))
        "$($file.Name) $($file.Length) $($page.Width) by $($page.Height)"
        $page.Dispose()
        if ($Images) {
            Copy-Item $png $Images -Force
            $page = [ZcelOracle.Metafiles]::Play([IO.File]::ReadAllBytes($file.FullName), 720, 540)
            $page.Save("$Images\$($file.BaseName).gdi.png", [Drawing.Imaging.ImageFormat]::Png)
        }
    }
} finally {
    Stop-OwnExcel $x
    Remove-Item $temp -Recurse -Force -Confirm:$false
}
