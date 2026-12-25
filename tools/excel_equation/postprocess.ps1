# Reads structures-raw.json, symbols-raw.json and the two workbooks, and
# writes tab.json, equations.json, symbols.json and structures.json.
$ErrorActionPreference = 'Stop'
$here = $env:ZCEL_EQUATION_OUT
if (-not $here -or -not (Test-Path $here)) { throw 'set ZCEL_EQUATION_OUT to a scratch folder' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
function Utf8NoBom($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding($false))) }
function Save-Json($path, $obj) { Utf8NoBom $path (($obj | ConvertTo-Json -Depth 14) + "`n") }

# shape name -> its a14:m elements, and the text of their m:t in order
function Read-Drawing([string] $xlsx, [string] $dir) {
    if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
    [IO.Compression.ZipFile]::ExtractToDirectory($xlsx, $dir)
    $map = [ordered]@{}
    $doc = New-Object System.Xml.XmlDocument
    $doc.PreserveWhitespace = $true
    $doc.Load((Join-Path $dir 'xl\drawings\drawing1.xml'))
    $ns = New-Object System.Xml.XmlNamespaceManager($doc.NameTable)
    $ns.AddNamespace('xdr', 'http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing')
    $ns.AddNamespace('a14', 'http://schemas.microsoft.com/office/drawing/2010/main')
    $ns.AddNamespace('mc', 'http://schemas.openxmlformats.org/markup-compatibility/2006')
    $ns.AddNamespace('m', 'http://schemas.openxmlformats.org/officeDocument/2006/math')
    foreach ($sp in $doc.SelectNodes('//xdr:sp[not(ancestor::mc:Fallback)]', $ns)) {
        $name = $sp.SelectSingleNode('xdr:nvSpPr/xdr:cNvPr/@name', $ns).Value
        $ms = @(); $t = ''
        foreach ($m in $sp.SelectNodes('.//a14:m', $ns)) {
            $ms += $m.OuterXml
            foreach ($mt in $m.SelectNodes('.//m:t', $ns)) { $t += $mt.InnerText }
        }
        $map[$name] = @{ omml = $ms; text = $t }
    }
    $map
}
# No part of a saved workbook may hold the account or machine name or a user's folder.
function Test-Clean([string] $dir) {
    $bad = @()
    $needles = @($env:USERNAME, $env:COMPUTERNAME, 'Users\', 'Users/') | Where-Object { $_ }
    foreach ($f in (Get-ChildItem $dir -Recurse -File)) {
        $text = [IO.File]::ReadAllText($f.FullName)
        foreach ($nd in $needles) { if ($text.IndexOf($nd, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $bad += $f.FullName.Substring($dir.Length + 1) } }
    }
    , $bad
}
function Label($n) { $n -replace '^Equation (Structure|Symbol) ', '' }
$how = 'Excel for Windows, English (US) UI, its own hidden process on a desktop of its own; names, types and states read through UI Automation of the ribbon with the Equation tab showing (a text box holding an empty math zone being edited); entries invoked with the UIA Invoke pattern; text read back through TextFrame2 (MathZones(1).Text, TextRange.Text); OMML taken from xl/drawings/drawing1.xml of the workbook Excel saved.'

# ---- structures and built-in equations
$raw = Get-Content "$here\structures-raw.json" -Raw | ConvertFrom-Json
$draw = Read-Drawing "$here\structures.xlsx" "$here\structures-unzipped"
$bad = Test-Clean "$here\structures-unzipped"
"structures.xlsx parts holding a personal name or path: " + $(if ($bad.Count) { $bad -join ', ' } else { 'none' })
function Entry($e) {
    $o = [ordered]@{ index = $e.index; heading = $e.heading; name = $e.name; label = (Label $e.name); enabled = $e.enabled; tile_width_px = $e.width_px; tile_height_px = $e.height_px
        shape = $e.shape; inserted = $e.inserted; math_zones = $e.zones; zone_text = $e.zone_text; zone_text_codepoints = $e.zone_text_codepoints
        linear_text = $e.linear_text; linear_codepoints = $e.linear_codepoints; omml = $null }
    if ($e.PSObject.Properties['error']) { $o.error = $e.error }
    if ($e.PSObject.Properties['linear_error']) { $o.linear_error = $e.linear_error }
    if ($e.shape -and $draw.Contains($e.shape)) {
        $m = $draw[$e.shape].omml
        if ($m.Count -eq 1) { $o.omml = $m[0] } elseif ($m.Count -gt 1) { $o.omml = $m[0]; $o.omml_all = $m }
    }
    $o
}
$sg = @(); $eq = $null
foreach ($g in $raw.galleries) {
    $o = [ordered]@{ index = $g.index; name = $g.name; automation_id = $g.automation_id; control_type = $g.control_type; enabled = $g.enabled
        headings = @($g.headings); other_controls_in_dropdown = @($g.other_controls); entry_count = @($g.entries).Count; entries = @($g.entries | ForEach-Object { Entry $_ }) }
    if ($g.automation_id -eq 'EquationInsertGallery') { $eq = $o } else { $sg += $o }
    "{0,-30} {1,3} entries, {2,3} with omml, {3} errors" -f $g.name, $o.entry_count, @($o.entries | Where-Object { $_.omml }).Count, @($o.entries | Where-Object { $_.Contains('error') }).Count
}
$notes = [ordered]@{
    zone_text = 'MathZones(1).Text of the box right after the entry was invoked (the built-up form: each structure character and each empty placeholder reads as a space).'
    linear_text = 'TextRange.Text of a duplicate of the box after EquationLinearFormat was run on it; the box that was saved, and its omml, were not converted.'
    omml = 'The <a14:m> element of the shape named in "shape", from xl/drawings/drawing1.xml of the workbook, as XmlDocument.OuterXml gives it (namespace declarations added).'
    tile_px = 'Size of the entry''s tile in the dropdown in physical pixels at the display scale of the machine (not recorded); only the ratios mean anything.'
}
Save-Json "$here\structures.json" ([ordered]@{ source = $how; excel_version = $raw.excel_version; excel_build = $raw.excel_build; workbook = 'structures.xlsx'; notes = $notes; galleries = $sg })
if ($eq) {
    Save-Json "$here\equations.json" ([ordered]@{ source = $how; excel_version = $raw.excel_version; excel_build = $raw.excel_build; workbook = 'structures.xlsx'; notes = $notes
            gallery = [ordered]@{ name = $eq.name; automation_id = $eq.automation_id; control_type = $eq.control_type; group = 'Tools'
                names_in_order = @($eq.headings); commands_at_foot = @($eq.other_controls_in_dropdown | Where-Object { $_.class -notin 'NetUIScrollBar', 'NetUIGrippie' })
                other_controls_in_dropdown = $eq.other_controls_in_dropdown
                structure_note = 'Each built-in equation is a category of its own in the dropdown: the category heading is the equation''s name ("names_in_order"), and holds one tile whose UIA name is "Equation Structure <name>".'
                entries = $eq.entries } })
}

# ---- tab and symbols
if ((Test-Path "$here\symbols-raw.json") -and (Test-Path "$here\symbols.xlsx")) {
    $raw = Get-Content "$here\symbols-raw.json" -Raw | ConvertFrom-Json
    Save-Json "$here\tab.json" ([ordered]@{ source = $how; excel_version = $raw.excel_version; excel_build = $raw.excel_build
            notes = [ordered]@{ automation_id = 'The UIA AutomationId of a ribbon control is its idMso; mso_label, mso_screentip, mso_supertip and mso_enabled are CommandBars.GetLabelMso / GetScreentipMso / GetSupertipMso / GetEnabledMso of that id.'; order = 'Groups and controls in UIA control-view order.' }
            tab = $raw.tab })
    $draw = Read-Drawing "$here\symbols.xlsx" "$here\symbols-unzipped"
    $bad = Test-Clean "$here\symbols-unzipped"
    "symbols.xlsx parts holding a personal name or path: " + $(if ($bad.Count) { $bad -join ', ' } else { 'none' })
    $sets = @()
    foreach ($s in $raw.sets) {
        $entries = @(); $byShape = [ordered]@{}
        foreach ($e in $s.entries) {
            $o = [ordered]@{ index = $e.index; subset = $e.subset; name = $e.name; label = $e.label; text = $e.text; codepoints = $e.codepoints; shape = $e.shape }
            if ($e.PSObject.Properties['anomaly']) { $o.not_simply_appended = $e.anomaly }
            if ($e.PSObject.Properties['error']) { $o.error = $e.error }
            if ($e.shape) { if (-not $byShape.Contains($e.shape)) { $byShape[$e.shape] = '' }; $byShape[$e.shape] += [string]$e.text }
            $entries += $o
        }
        $agree = $true; $boxes = @()
        foreach ($k in $byShape.Keys) {
            $saved = if ($draw.Contains($k)) { $draw[$k].text } else { $null }
            $same = ($saved -ceq $byShape[$k])
            if (-not $same) { $agree = $false }
            $boxes += [ordered]@{ shape = $k; read_back_equals_saved_m_t = $same }
        }
        $sets += [ordered]@{ index = $s.index; name = $s.name; entry_count = $entries.Count; subsets = @($s.subsets); band_grid_same_as_dropdown = $s.band_grid_matches; saved_omml_text_agrees = $agree; boxes = $boxes; entries = $entries }
        "{0,-22} {1,3} entries, {2,3} with code points, {3} not simply appended, saved text agrees: {4}" -f $s.name, $entries.Count, @($entries | Where-Object { $_.codepoints }).Count, @($entries | Where-Object { $_.Contains('not_simply_appended') }).Count, $agree
    }
    Save-Json "$here\symbols.json" ([ordered]@{ source = $how; excel_version = $raw.excel_version; excel_build = $raw.excel_build; workbook = 'symbols.xlsx'
            notes = [ordered]@{
                codepoints = 'The characters TextRange.Text of the box gained when the entry was invoked in a math zone (entries of a set were invoked one after another into one box; an entry whose characters were not simply appended was invoked again alone in a new box, and "not_simply_appended" says what was seen). Letters come back as the mathematical italic code points Excel stores in a math zone.'
                saved_omml_text_agrees = 'True when the m:t text of every box of the set in the saved workbook equals the characters read back, joined in order.'
                names = 'UIA Name of each entry; "label" is the name without its "Equation Symbol " prefix. HelpText was empty for every entry; tooltips were not read.'
                filter = 'The sets are the entries of the "Gallery Filter" menu at the top of the dropped-down gallery; the sub-sets are the category headings of the gallery once a set is chosen.'
            }
            filter_control = $raw.filter_control; set_selected_at_start = $raw.filter_selected_at_start; set_selected_at_end = $raw.filter_label_at_end
            set_names = @($raw.sets | ForEach-Object { $_.name }); sets = $sets })
}
