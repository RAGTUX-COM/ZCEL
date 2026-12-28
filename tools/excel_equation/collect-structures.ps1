# Structures galleries and the Equation gallery of the Equation tab: names,
# headings, and what each entry puts into a fresh math zone.
param([int] $Only = 0, [int] $Limit = 0, [string] $Tag = 'structures', [int] $Seconds = 1500)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lib.ps1"
$ids = 'EquationFractionGallery', 'EquationScriptGallery', 'EquationRadicalGallery', 'EquationIntegralGallery', 'EquationLargeOperatorGallery', 'EquationDelimiterGallery', 'EquationFunctionGallery', 'EquationAccentGallery', 'EquationLimitGallery', 'EquationOperatorGallery', 'EquationMatrixGallery', 'EquationInsertGallery'
$result = [ordered]@{ excel_version = $null; excel_build = $null; galleries = @() }
$x = Start-OffscreenExcel -Seconds $Seconds -Tag "-$Tag"
$n = 0
try {
    "desktop $($script:Desk)"
    $result.excel_version = [string]$x.Version; $result.excel_build = [string]$x.Build
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Galleries'
    $root = $A::FromHandle([IntPtr]$x.Hwnd)
    $gi = 0
    foreach ($id in $ids) {
        $gi++
        if ($Only -and $gi -ne $Only) { continue }
        $prefix = if ($id -eq 'EquationInsertGallery') { 'B' } else { "S_$gi" }
        # The first box of the gallery also serves to list it.
        $box = New-EquationBox $x $s 'probe' $n
        $low = Get-EquationBand $root
        $g = ById $low $id
        $gal = [ordered]@{ index = $gi; name = $g.Current.Name; automation_id = $id; control_type = $g.Current.ControlType.ProgrammaticName.Replace('ControlType.', ''); enabled = $g.Current.IsEnabled; headings = @(); other_controls = @(); entries = @() }
        $g.GetCurrentPattern($EC).Expand()
        [void](Wait-Until { (ByClass $g 'NetUIGalleryButton').Count -gt 0 })
        Start-Sleep -Milliseconds 500
        $ei = 0
        foreach ($cat in (ByClass $g 'NetUIGalleryCategoryContainer')) {
            $gal.headings += $cat.Current.Name
            foreach ($k in (Kids $cat)) {
                if ($k.Current.ClassName -eq 'NetUIGalleryButton') {
                    $ei++
                    $r = $k.Current.BoundingRectangle
                    $gal.entries += [ordered]@{ index = $ei; heading = $cat.Current.Name; name = $k.Current.Name; enabled = $k.Current.IsEnabled; width_px = (ConvertTo-SafeInt $r.Width); height_px = (ConvertTo-SafeInt $r.Height) }
                } else { $gal.other_controls += [ordered]@{ under = $cat.Current.Name; control_type = $k.Current.ControlType.ProgrammaticName.Replace('ControlType.', ''); name = $k.Current.Name; class = $k.Current.ClassName } }
            }
        }
        # Anything in the dropdown that is no category: commands at its foot.
        $cont = (ByClass $g 'NetUIGalleryContainer') | Select-Object -First 1
        if ($cont) { foreach ($k in (Kids $cont)) { if ($k.Current.ClassName -ne 'NetUIGalleryCategoryContainer') { $gal.other_controls += [ordered]@{ under = ''; control_type = $k.Current.ControlType.ProgrammaticName.Replace('ControlType.', ''); name = $k.Current.Name; class = $k.Current.ClassName; enabled = $k.Current.IsEnabled } } } }
        $g.GetCurrentPattern($EC).Collapse()
        [void]$s.Range('A1').Select(); $box.Delete()
        "$id : $($gal.entries.Count) entries, headings: $($gal.headings -join ' | ')"
        foreach ($e in $gal.entries) {
            if ($Limit -and $e.index -gt $Limit) { break }
            $shape = "${prefix}_$($e.index)"
            try {
                $sw = [Diagnostics.Stopwatch]::StartNew(); $tm = @()
                $box = New-EquationBox $x $s $shape $n; $n++; $tm += $sw.ElapsedMilliseconds
                $e.shape = $shape
                $low = Get-EquationBand $root
                $tm += $sw.ElapsedMilliseconds
                $g = ById $low $id
                $tm += $sw.ElapsedMilliseconds
                $g.GetCurrentPattern($EC).Expand()
                $tm += $sw.ElapsedMilliseconds
                $items = $null
                [void](Wait-Until { $script:items = ByClass $g 'NetUIGalleryButton'; $script:items.Count -ge $gal.entries.Count })
                $tm += $sw.ElapsedMilliseconds
                $it = $script:items[$e.index - 1]
                if ($it.Current.Name -ne $e.name) { throw "item $($e.index) is '$($it.Current.Name)', expected '$($e.name)'" }
                $it.GetCurrentPattern($IV).Invoke()
                $changed = Wait-Until { $box.TextFrame2.TextRange.Text -notlike 'Type equation*' } 2500
                Start-Sleep -Milliseconds 250
                $tm += $sw.ElapsedMilliseconds
                $e.inserted = $changed
                $e.dropdown_after = [string]$g.GetCurrentPattern($EC).Current.ExpandCollapseState
                if ($e.dropdown_after -ne 'Collapsed') { $g.GetCurrentPattern($EC).Collapse() }
                $e.shapes_after = $s.Shapes.Count
                $e.zones = $box.TextFrame2.TextRange.MathZones().Count
                $t = [string]$box.TextFrame2.TextRange.Text
                $e.box_text = $t; $e.box_text_codepoints = Get-CodePoints $t
                if ($e.zones -ge 1) { $z = [string]$box.TextFrame2.TextRange.MathZones(1).Text; $e.zone_text = $z; $e.zone_text_codepoints = Get-CodePoints $z }
                [void]$s.Range('A1').Select()
                $tm += $sw.ElapsedMilliseconds
                # The linear form, read from a copy so that the box itself stays as inserted.
                try {
                    $dup = $box.Duplicate(); $dup.Name = 'dup'
                    [void]$dup.Select()
                    $x.CommandBars.ExecuteMso('EquationLinearFormat')
                    Start-Sleep -Milliseconds 200
                    $l = [string]$dup.TextFrame2.TextRange.Text
                    $e.linear_text = $l; $e.linear_codepoints = Get-CodePoints $l
                } catch { $e.linear_error = "$_" } finally { [void]$s.Range('A1').Select(); if ($dup) { $dup.Delete(); $dup = $null } }
                "  $shape ms: " + ($tm -join " ") + " " + $sw.ElapsedMilliseconds
            } catch { $e.error = "$_"; "  $shape ERROR $_"; try { [void]$s.Range('A1').Select() } catch {} }
        }
        $result.galleries += $gal
    }
    "dialogs/own windows at end:"; foreach ($o in (OwnWindows)) { "  " + $o.Current.ClassName }
} catch { "ERROR: $_ at line " + $_.InvocationInfo.ScriptLineNumber; throw } finally {
    try {
        Save-Json "$Out\$Tag-raw.json" $result
        [void]$s.Range('A1').Select()
        $wb.RemovePersonalInformation = $true
        $file = "$Out\$Tag.xlsx"
        if (Test-Path $file) { Remove-Item $file }
        $wb.SaveAs($file, 51)
        "saved $Tag.xlsx with $($s.Shapes.Count) shapes"
    } catch { "SAVE ERROR: $_" }
    Stop-OwnExcel $x
    "excel left: " + [bool](Get-Process -Id $script:XlPid -ErrorAction SilentlyContinue)
}


