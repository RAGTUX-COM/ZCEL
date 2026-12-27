# The Equation tab's groups and controls, and its Symbols gallery: the
# sets, their sub-sets, every entry's name, and the characters each entry
# puts into a math zone.
param([int] $Only = 0, [int] $Limit = 0, [string] $Tag = 'symbols', [int] $Seconds = 2400)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lib.ps1"
function TypeName($e) { $e.Current.ControlType.ProgrammaticName.Replace('ControlType.', '') }
function Describe($x, $e) {
    $c = $e.Current
    $o = [ordered]@{ name = $c.Name; control_type = (TypeName $e); automation_id = $c.AutomationId; class = $c.ClassName; enabled = $c.IsEnabled; patterns = (Get-Patterns $e); help_text = $c.HelpText; access_key = $c.AccessKey }
    try { $o.toggle_state = [string]$e.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState } catch {}
    if ($c.AutomationId) {
        try { $o.mso_label = $x.CommandBars.GetLabelMso($c.AutomationId) } catch {}
        try { $o.mso_screentip = $x.CommandBars.GetScreentipMso($c.AutomationId) } catch {}
        try { $o.mso_supertip = $x.CommandBars.GetSupertipMso($c.AutomationId) } catch {}
        try { $o.mso_enabled = $x.CommandBars.GetEnabledMso($c.AutomationId) } catch {}
    }
    $o
}
$result = [ordered]@{ excel_version = $null; excel_build = $null; tab = $null; sets = @() }
$x = Start-OffscreenExcel -Seconds $Seconds -Tag "-$Tag"
$n = 0
try {
    "desktop $($script:Desk)"
    $result.excel_version = [string]$x.Version; $result.excel_build = [string]$x.Build
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Symbols'
    $root = $A::FromHandle([IntPtr]$x.Hwnd)
    $box = New-EquationBox $x $s 'probe' 0
    $low = Get-EquationBand $root

    # 1. The tab.
    $tabEl = (Kids $low)[0]
    $tab = [ordered]@{ name = $tabEl.Current.Name; control_type = (TypeName $tabEl); class = $tabEl.Current.ClassName; tab_group = $null; groups = @() }
    $ct = New-Object System.Windows.Automation.PropertyCondition($A::ClassNameProperty, 'NetUITabGroup')
    $tabs = ByName $root 'Ribbon Tabs'
    $tab.tab_groups_showing = @(); $tab.tabs_showing = @()
    foreach ($k in (Kids $tabs)) {
        if ($k.Current.ClassName -eq 'NetUITabGroup') { $tab.tab_groups_showing += [ordered]@{ name = $k.Current.Name; tabs = @((Kids $k) | ForEach-Object { $_.Current.Name }) } }
        elseif ($k.Current.ClassName -eq 'NetUIRibbonTab') { $tab.tabs_showing += $k.Current.Name }
    }
    foreach ($grp in (Kids $tabEl)) {
        $g = [ordered]@{ name = $grp.Current.Name; control_type = (TypeName $grp); class = $grp.Current.ClassName; enabled = $grp.Current.IsEnabled; controls = @() }
        foreach ($k in (Kids $grp)) {
            $d = Describe $x $k
            if ($k.Current.ClassName -eq 'NetUIElement') {
                # The Symbols gallery in the band: its anchor, the grid of the set showing, the button that drops it down.
                $d.children = @()
                foreach ($kk in (Kids $k)) {
                    $dd = Describe $x $kk; $dd.children = @()
                    foreach ($k3 in (Kids $kk)) {
                        $d3 = Describe $x $k3
                        $grid = $k3.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($A::ClassNameProperty, 'NetUIGalleryButtonGroup')))
                        if ($grid) { $d3.grid = [ordered]@{ name = $grid.Current.Name; control_type = (TypeName $grid); class = $grid.Current.ClassName; item_count = (Kids $grid).Count; item_control_type = 'ListItem' } }
                        $dd.children += $d3
                    }
                    $d.children += $dd
                }
            }
            $g.controls += $d
        }
        $tab.groups += $g
    }
    $result.tab = $tab
    "tab: " + (($tab.groups | ForEach-Object { $_.name + '(' + $_.controls.Count + ')' }) -join ', ')
    Save-Json "$Out\$Tag-raw.json" $result

    # 2. The sets of the Symbols gallery.
    function Get-Filter($sg) { (ByClass $sg 'NetUIAnchor') | Select-Object -First 1 }
    function Open-Filter {
        $script:low = Get-EquationBand $root
        $script:sg = ById $script:low 'EquationSymbolsInsertGallery'
        $script:sg.GetCurrentPattern($EC).Expand()
        [void](Wait-Until { $null -ne (Get-Filter $script:sg) })
        $f = Get-Filter $script:sg
        $f.GetCurrentPattern($EC).Expand()
        [void](Wait-Until { (ByClass $f 'NetUIGalleryButton').Count -gt 0 })
        Start-Sleep -Milliseconds 300
        , @(ByClass $f 'NetUIGalleryButton')
    }
    $fi = Open-Filter
    $setNames = @($fi | ForEach-Object { $_.Current.Name })
    $result.filter_selected_at_start = @($fi | Where-Object { $_.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected } | ForEach-Object { $_.Current.Name })
    $f = Get-Filter $script:sg
    $result.filter_control = [ordered]@{ group = 'Gallery Filters'; name = $f.Current.Name; control_type = (TypeName $f); class = $f.Current.ClassName }
    "sets: " + ($setNames -join ' | ') + "  selected: " + ($result.filter_selected_at_start -join ',')
    $f.GetCurrentPattern($EC).Collapse(); $script:sg.GetCurrentPattern($EC).Collapse()
    [void]$s.Range('A1').Select(); $box.Delete()

    function Get-GridItems {
        $l = Get-EquationBand $root
        $g = ById $l 'EquationSymbolsInsertGallery'
        , @(ByClass $g 'NetUIGalleryButton')
    }
    $si = 0
    foreach ($setName in $setNames) {
        $si++
        if ($Only -and $si -ne $Only) { continue }
        $set = [ordered]@{ index = $si; name = $setName; subsets = @(); entries = @() }
        $box = New-EquationBox $x $s "Y_${si}_1" $n; $n++
        $fi = Open-Filter
        $pick = $fi | Where-Object { $_.Current.Name -eq $setName } | Select-Object -First 1
        $pick.GetCurrentPattern($IV).Invoke()
        Start-Sleep -Milliseconds 800
        $cont = (ByClass $script:sg 'NetUIGalleryContainer') | Where-Object { $_.Current.Name -eq 'Equation Symbols' } | Select-Object -First 1
        $set.filter_label_after = (Get-Filter $script:sg).Current.Name
        $ei = 0
        foreach ($cat in (Kids $cont)) {
            if ($cat.Current.ClassName -ne 'NetUIGalleryCategoryContainer') { continue }
            $names = @()
            foreach ($k in (Kids $cat)) { if ($k.Current.ClassName -eq 'NetUIGalleryButton') { $ei++; $names += $k.Current.Name; $set.entries += [ordered]@{ index = $ei; subset = $cat.Current.Name; name = $k.Current.Name; label = ($k.Current.Name -replace '^Equation Symbol ', ''); help_text = $k.Current.HelpText } } }
            $set.subsets += [ordered]@{ name = $cat.Current.Name; count = $names.Count }
        }
        $script:sg.GetCurrentPattern($EC).Collapse()
        Start-Sleep -Milliseconds 300
        "set $si $setName : $($set.entries.Count) entries; subsets: " + (($set.subsets | ForEach-Object { $_.name + '(' + $_.count + ')' }) -join ' | ')
        $items = Get-GridItems
        $set.band_grid_matches = ($items.Count -eq $set.entries.Count)
        if ($set.band_grid_matches) { for ($i = 0; $i -lt $items.Count; $i++) { if ($items[$i].Current.Name -ne $set.entries[$i].name) { $set.band_grid_matches = $false } } }
        if (-not $set.band_grid_matches) { "  band grid differs from dropdown ($($items.Count) items)" }
        else {
            $prev = ''; $boxNo = 1; $boxName = "Y_${si}_1"
            foreach ($e in $set.entries) {
                if ($Limit -and $e.index -gt $Limit) { break }
                try {
                    $before = [string]$box.TextFrame2.TextRange.Text
                    $items[$e.index - 1].GetCurrentPattern($IV).Invoke()
                    [void](Wait-Until { [string]$box.TextFrame2.TextRange.Text -ne $before } 1500)
                    $now = [string]$box.TextFrame2.TextRange.Text
                    if ($now -like 'Type equation*') { $now = '' }
                    if ($now.Length -gt $prev.Length -and $now.StartsWith($prev, [StringComparison]::Ordinal)) {
                        $add = $now.Substring($prev.Length)
                        $e.text = $add; $e.codepoints = Get-CodePoints $add; $e.shape = $boxName; $e.offset_in_shape = $prev.Length
                        $prev = $now
                    } else {
                        # Not simply appended: once more, alone in a box of its own, which then goes on collecting.
                        $e.anomaly = "after: " + (Get-CodePoints $now) + " ; before: " + (Get-CodePoints $prev)
                        [void]$s.Range('A1').Select()
                        $boxNo++; $boxName = "Y_${si}_$boxNo"
                        $box = New-EquationBox $x $s $boxName $n; $n++
                        $items = Get-GridItems
                        $items[$e.index - 1].GetCurrentPattern($IV).Invoke()
                        [void](Wait-Until { [string]$box.TextFrame2.TextRange.Text -notlike 'Type equation*' } 1500)
                        $now = [string]$box.TextFrame2.TextRange.Text
                        if ($now -like 'Type equation*') { $now = '' }
                        $e.text = $now; $e.codepoints = Get-CodePoints $now; $e.shape = $boxName; $e.offset_in_shape = 0
                        $prev = $now
                        "  $($e.index) '$($e.label)' alone: $($e.codepoints) ($($e.anomaly))"
                    }
                } catch { $e.error = "$_"; "  $($e.index) ERROR $_" }
            }
        }
        [void]$s.Range('A1').Select()
        $result.sets += $set
        Save-Json "$Out\$Tag-raw.json" $result
    }
    # The set showing is put back to the first, as it was found.
    $box = New-EquationBox $x $s 'probe' $n
    $fi = Open-Filter
    ($fi | Where-Object { $_.Current.Name -eq $result.filter_selected_at_start[0] } | Select-Object -First 1).GetCurrentPattern($IV).Invoke()
    Start-Sleep -Milliseconds 800
    $result.filter_label_at_end = (Get-Filter $script:sg).Current.Name
    $script:sg.GetCurrentPattern($EC).Collapse()
    [void]$s.Range('A1').Select(); $box.Delete()
    "filter at end: $($result.filter_label_at_end)"
    "own windows at end:"; foreach ($o in (OwnWindows)) { "  " + $o.Current.ClassName }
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
