# Has Excel for Windows make the workbooks zcel's pictures are tested on:
#
#   pictures.xlsx           pictures cropped, turned, bordered, with their
#                           colours changed and with effects; linked ones; a
#                           sheet with a background
#   pictures-in-cells.xlsx  pictures in cells, and what formulas make of them
#   picture-styles.xlsx     the Picture Styles gallery, a picture a style
#   picture-colors.xlsx     what the Color and Transparency menus write
#
#   pwsh tools/oracle/windows/make-pictures.ps1 [-Out dir] [-Pdf dir] [-Galleries]
#
# The last two are made with -Galleries only: the galleries have no COM of
# their own, so their items are invoked over UI Automation, in an Excel that
# shows. A busy machine is slow to fill a menu: what is not found is named,
# and the script is run again. picture-files.py makes the images. With -Pdf
# each sheet is exported there too, which is what the colours, the blurs and
# the places of effects were measured on.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Pdf,
    [switch] $Galleries
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
# Linked pictures are named in the file by where they are: a folder that is
# nobody's.
$Files = "$env:ProgramData\zcel-pictures"
New-Item -ItemType Directory -Force $Files | Out-Null
python "$PSScriptRoot\picture-files.py" $Files
if ($Pdf) { $Pdf = [IO.Path]::GetFullPath($Pdf); New-Item -ItemType Directory -Force $Pdf | Out-Null }

$x = Start-OwnExcel -Seconds 1200
function Book {
    $wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
    $wb.Styles.Item('Normal').Font.Name = 'Calibri'
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $wb
}
function Save($wb, $name) {
    if ($Pdf) {
        foreach ($s in $wb.Sheets) { $s.PageSetup.Zoom = 50; $s.ExportAsFixedFormat(0, "$Pdf\$name $($s.Name).pdf"); $s.PageSetup.Zoom = 100 }
    }
    $wb.SaveAs("$Out\$name.xlsx", 51); $wb.Close($false)
    "$name.xlsx"
}
function Put($name, $file = 'photo.png', $link = 0, $keep = -1) {
    $left = 20 + 260 * ($script:n % 5); $top = 20 + 200 * [math]::Floor($script:n / 5); $script:n++
    $p = $script:s.Shapes.AddPicture("$Files\$file", $link, $keep, $left, $top, -1, -1); $p.Name = $name
    $p
}
function Command($id) {
    foreach ($try in 1..40) {
        if ($x.CommandBars.GetEnabledMso($id)) { $x.CommandBars.ExecuteMso($id); Start-Sleep -Milliseconds 700; return }
        Start-Sleep -Milliseconds 250
    }
    throw "$id is not to be had"
}
try {
    # A command of the ribbon is there for what is selected in a window that shows.
    Show-OwnExcel $x
    foreach ($port in 0..15) {
        try { $x.ActivePrinter = 'Microsoft Print to PDF on Ne{0:00}:' -f $port; break } catch {}
    }

    # ---- Pictures -------------------------------------------------------
    $wb = Book; $script:s = $wb.Sheets(1); $s.Name = 'Pictures'; $script:n = 0
    [void] (Put 'plain')
    [void] (Put 'plain jpg' 'photo.jpg')
    $p = Put 'cropped'; $f = $p.PictureFormat; $f.CropLeft = 30; $f.CropTop = 10; $f.CropRight = 15
    $p = Put 'oval'; $p.AutoShapeType = 9
    $p = Put 'cropped star'; $p.PictureFormat.CropLeft = 30; $p.PictureFormat.CropRight = 30; $p.AutoShapeType = 92
    $p = Put 'filled'; $p.LockAspectRatio = 0; $p.Width = 100; $p.Height = 100; $p.Select(); Command 'PictureFillCrop'; [void] $s.Range('A1').Select()
    $p = Put 'fitted'; $p.LockAspectRatio = 0; $p.Width = 100; $p.Height = 100; $p.Select(); Command 'PictureFitCrop'; [void] $s.Range('A1').Select()
    $p = Put 'turned 30'; $p.Rotation = 30
    $p = Put 'turned 90'; $p.Rotation = 90
    $p = Put 'flipped'; $p.Flip(0)
    $p = Put 'border'; $p.Line.Visible = -1; $p.Line.ForeColor.RGB = 0x0000FF; $p.Line.Weight = [single] 4.5; $p.Line.DashStyle = 4
    $p = Put 'bright' 'ramp.png'; $p.PictureFormat.Brightness = [single] 0.7
    $p = Put 'dark' 'ramp.png'; $p.PictureFormat.Brightness = [single] 0.3
    $p = Put 'contrast' 'ramp.png'; $p.PictureFormat.Contrast = [single] 0.8
    $p = Put 'flat' 'ramp.png'; $p.PictureFormat.Contrast = [single] 0.2
    $p = Put 'both' 'ramp.png'; $p.PictureFormat.Contrast = [single] 0.7; $p.PictureFormat.Brightness = [single] 0.6
    $p = Put 'gray' 'ramp.png'; $p.PictureFormat.ColorType = 2
    $p = Put 'black and white' 'ramp.png'; $p.PictureFormat.ColorType = 3
    $p = Put 'washout' 'ramp.png'; $p.PictureFormat.ColorType = 4
    $p = Put 'clear colour' 'ramp.png'; $p.PictureFormat.TransparentBackground = -1; $p.PictureFormat.TransparencyColor = 0
    foreach ($m in 'PictureReset', 'PictureResetAndSize') {
        $p = Put $m; $p.PictureFormat.CropLeft = 30; $p.Rotation = 30; $p.LockAspectRatio = 0; $p.Width = 90
        $p.Line.Visible = -1; $p.Line.Weight = 4; $p.PictureFormat.Brightness = [single] 0.7; $p.AutoShapeType = 9
        $p.SoftEdge.Radius = 5; $p.Flip(0); $p.Select(); Command $m
    }

    # ---- Effects --------------------------------------------------------
    $script:s = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $s.Name = 'Effects'; $script:n = 0
    foreach ($i in 21..43) { $p = Put "shadow $i"; $p.Shadow.Type = $i }
    foreach ($i in 1..9) { $p = Put "reflection $i"; $p.Reflection.Type = $i }
    foreach ($i in 1..6) { $p = Put "soft edge $i"; $p.SoftEdge.Type = $i }
    $p = Put 'glow'; $p.Glow.Radius = 10; $p.Glow.Color.RGB = 0xFF0000

    # ---- Linked pictures, and a background ------------------------------
    $script:s = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $s.Name = 'Linked'; $script:n = 0
    [void] (Put 'linked' 'photo.png' -1 0)
    [void] (Put 'linked and kept' 'photo.png' -1 -1)
    $b = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $b.Name = 'Background'
    $b.SetBackgroundPicture("$Files\tile.png"); $b.Range('B2').Value2 = 'text'
    $b.Range('B4').Value2 = 'filled'; $b.Range('B4').Interior.Color = 0x00FFFF
    $wb.Sheets(1).Activate()
    Save $wb 'pictures'

    # ---- Pictures in cells ----------------------------------------------
    $wb = Book; $c = $wb.Sheets(1); $c.Name = 'Cells'
    $c.Range('A:A').ColumnWidth = 20; $c.Range('1:4').RowHeight = 60
    function InCell($address, $file, $alt) {
        $r = $c.Range($address)
        $q = $c.Shapes.AddPicture("$Files\$file", 0, -1, $r.Left + 2, $r.Top + 2, -1, -1)
        if ($alt) { $q.AlternativeText = $alt }
        [void] $q.Select(); $q.PlacePictureInCell()
    }
    InCell 'A1' 'photo.png' 'A photo'
    InCell 'A2' 'ramp.png' ''
    InCell 'A3' 'photo.png' 'A photo'
    $c.Range('A2').HorizontalAlignment = -4131; $c.Range('A2').VerticalAlignment = -4160
    $c.Range('A3').HorizontalAlignment = -4152; $c.Range('A3').VerticalAlignment = -4107
    $c.Range('C1').Value2 = 'x'
    $formulas = '=A1', '=A1+1', '=A1&""', '=ISERROR(A1)', '=ISTEXT(A1)', '=ISNUMBER(A1)', '=ISBLANK(A1)', '=TYPE(A1)',
        '=ERROR.TYPE(A1)', '=IFERROR(A1,"err")', '=LEN(A1)', '=COUNTA(A1:A3)', '=COUNT(A1:A3)', '=SUM(A1:A3)', '=A1=A3',
        '=A1=A2', '=IF(TRUE,A1,0)', '=INDEX(A1:A3,2)', '=ISNA(A1)', '=ISNONTEXT(A1)', '=N(A1)', '=T(A1)', '=VALUETOTEXT(A1)',
        '=XLOOKUP("x",C1,A1)', '=COUNTIF(A1:A3,A1)', '=ISLOGICAL(A1)', '=CELL("type",A1)', '=COUNTBLANK(A1:A3)',
        '=UNIQUE(A1:A3)', '=IF(A1,1,2)', '=CONCAT(A1)', '=ISERR(A1)', '=A1:A3', '=SORT(A1:A3)', '=ARRAYTOTEXT(A1)',
        '=TEXTJOIN(",",TRUE,A1)', '=VLOOKUP(A1,A1:A3,1,FALSE)', '=MATCH(A3,A1:A3,0)'
    $r = 1; foreach ($k in $formulas) { $c.Cells($r, 8).Formula2 = $k; $r += 4 }
    $x.Calculate(); [void] $c.Range('A1').Select()
    Save $wb 'pictures-in-cells'

    # ---- The galleries --------------------------------------------------
    if ($Galleries) {
        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
        $E = [System.Windows.Automation.AutomationElement]; $Down = [System.Windows.Automation.TreeScope]::Descendants
        $Type = [System.Windows.Automation.ControlType]
        $Invoke = [System.Windows.Automation.InvokePattern]::Pattern; $Expand = [System.Windows.Automation.ExpandCollapsePattern]::Pattern
        function Find($root, $name, $type) {
            $is = New-Object System.Windows.Automation.PropertyCondition($E::NameProperty, $name)
            if ($type) { $is = New-Object System.Windows.Automation.AndCondition($is, (New-Object System.Windows.Automation.PropertyCondition($E::ControlTypeProperty, $type))) }
            $root.FindFirst($Down, $is)
        }
        $items = New-Object System.Windows.Automation.PropertyCondition($E::ControlTypeProperty, $Type::ListItem)
        $x.WindowState = -4137
        function Tab($wb) {
            $p = Put 'first'; $p.Select()
            # Each workbook has a window of its own.
            $script:window = $E::FromHandle([IntPtr] $x.Hwnd)
            foreach ($try in 1..20) { Start-Sleep 1; if ($tab = Find $window 'Picture Format') { break } }
            $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 2
        }

        $wb = Book; $script:s = $wb.Sheets(1); $s.Name = 'Styles'; $script:n = 0; Tab $wb
        $grid = Find (Find $window 'Lower Ribbon') 'Quick Styles' $Type::DataGrid
        $names = @($grid.FindAll([System.Windows.Automation.TreeScope]::Children, $items) | ForEach-Object { $_.Current.Name })
        foreach ($name in $names) {
            $p = Put $name; $p.Select(); $done = $false
            foreach ($try in 1..5) {
                Start-Sleep -Milliseconds (300 * $try)
                $hit = Find (Find $window 'Lower Ribbon') $name $Type::ListItem
                if ($hit) { $hit.GetCurrentPattern($Invoke).Invoke(); Start-Sleep -Milliseconds 300; $done = $true; break }
            }
            if (-not $done) { "no $name" }
        }
        Save $wb 'picture-styles'

        $wb = Book; $script:s = $wb.Sheets(1); $s.Name = 'Colors'; $script:n = 0; Tab $wb
        function Open($menu, $wait) {
            $m = Find (Find $window 'Lower Ribbon') $menu $Type::MenuItem
            $m.GetCurrentPattern($Expand).Expand(); Start-Sleep -Milliseconds $wait; $m
        }
        function Close($m) { try { $m.GetCurrentPattern($Expand).Collapse() } catch {} }
        foreach ($menu in 'Color', 'Transparency') {
            $m = Open $menu 3000
            $names = @($m.FindAll($Down, $items) | ForEach-Object { $_.Current.Name }) -notmatch 'Saturation|Temperature'
            Close $m
            foreach ($name in $names) {
                $p = Put $name 'ramp.png'; $p.Select(); $done = $false
                foreach ($try in 1..5) {
                    $m = Open $menu (700 * $try); $hit = Find $m $name $Type::ListItem
                    if ($hit) { $hit.GetCurrentPattern($Invoke).Invoke(); Start-Sleep -Milliseconds 400; $done = $true; break }
                    Close $m
                }
                if (-not $done) { "no $name" }
            }
        }
        Save $wb 'picture-colors'
    }
} finally {
    Stop-OwnExcel $x
    Remove-Item -Recurse -Force $Files
}
python "$PSScriptRoot\scrub.py" (Get-ChildItem "$Out\picture*.xlsx")
