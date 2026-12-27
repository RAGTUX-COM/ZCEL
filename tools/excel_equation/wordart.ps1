# What Excel's WordArt gallery and Text Effects menu write, picked in a
# hidden Excel: the fixtures wordart-gallery.xlsx (each of the twenty
# styles inserted, G0 to G19), wordart-applied.xlsx (styles, effects and
# transforms given to plain shapes) and wordart-cleared.xlsx (styles taken
# off again). Run it on a desktop of its own, since a gallery opens on
# whatever desktop Excel is on:
#
#   $env:ZCEL_EQUATION_OUT = <folder>
#   pwsh tools/excel_equation/rundesk.ps1 -Script <this file> -Log <file> -Seconds 1800
#   python tools/oracle/windows/scrub.py <folder>/wordart-*.xlsx
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lib.ps1"
function Again([scriptblock] $b) {
    foreach ($n in 1..12) { try { return (& $b) } catch { $e = $_; Start-Sleep -Milliseconds 700 } }
    throw $e
}
$x = Start-OffscreenExcel -Seconds 1700 -Tag 'wordart'
try {
    $root = $A::FromHandle([IntPtr]$x.Hwnd)
    function Book {
        $script:wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
        $script:sheet = $wb.Sheets(1); $script:n = 0
    }
    function Save($name) {
        Remove-Item "$Out\$name" -ErrorAction Ignore
        $wb.SaveAs("$Out\$name", 51); $wb.Close($false); "$name saved"
    }
    # ---- Each style inserted -----------------------------------------------
    Book
    foreach ($i in 0..19) {
        [void]$sheet.Range('A1').Select()
        [void](Again { SelectTab $root 'Insert' })
        [void](Again { Wait-Until { $script:g = ByName $root 'WordArt'; $script:g -and $script:g.Current.AutomationId -eq 'WordArtInsertGallery' } })
        Again { $g.GetCurrentPattern($EC).Expand() }
        [void](Again { Wait-Until { (ByClass $g 'NetUIGalleryButton').Count -ge 20 } })
        $before = $sheet.Shapes.Count
        Again { $k = (ByClass $g 'NetUIGalleryButton')[$i]; "G$i $($k.Current.Name)"; $k.GetCurrentPattern($IV).Invoke() }
        [void](Wait-Until { $sheet.Shapes.Count -gt $before } 4000)
        $sheet.Shapes($sheet.Shapes.Count).Name = "G$i"
    }
    Save 'wordart-gallery.xlsx'

    # ---- What is done to shapes there are ----------------------------------
    function New($name) {
        $b = $sheet.Shapes.AddShape(1, 20 + 120 * ($script:n % 8), 20 + 80 * [math]::Floor($script:n / 8), 100, 60)
        $script:n++
        $b.Name = $name; $b.TextFrame2.TextRange.Text = 'abc'
        $script:cur = $b
        [void]$sheet.Range('A1').Select(); [void]$b.Select()
        $b
    }
    # The ribbon with Shape Format on it, which comes a moment after the
    # selection and now and then not at all.
    function Low {
        foreach ($n in 1..15) {
            try {
                if (SelectTab $root 'Shape Format') {
                    Start-Sleep -Milliseconds 400
                    $l = ByName $root 'Lower Ribbon'
                    if ($l -and (ById $l 'TextEffectsMenu')) { return $l }
                }
            } catch {}
            if ($n % 4 -eq 0) { [void]$sheet.Range('A1').Select(); Start-Sleep -Milliseconds 300; [void]$cur.Select() }
            Start-Sleep -Milliseconds 500
        }
        throw 'no Shape Format tab'
    }
    function Pick($sub, $item) {
        $low = Low
        $m = Again { ById $low 'TextEffectsMenu' }
        Again { $m.GetCurrentPattern($EC).Expand() }; Start-Sleep -Milliseconds 700
        $at = Again {
            $y = ByName $m $sub
            foreach ($o in (OwnWindows)) { if (-not $y) { $y = ByName $o $sub } }
            if (-not $y) { throw "no $sub" }
            $y
        }
        Again { $at.GetCurrentPattern($EC).Expand() }; Start-Sleep -Milliseconds 900
        $it = Again {
            $y = ByClass $at 'NetUIGalleryButton' | Where-Object { $_.Current.Name -eq $item } | Select-Object -First 1
            if (-not $y) { throw "no $item" }
            $y
        }
        Again { $it.GetCurrentPattern($IV).Invoke() }
        Start-Sleep -Milliseconds 500
    }
    Book
    foreach ($i in 0, 4, 6, 8, 14, 19) { (New "style $i").TextFrame2.WordArtformat = 30 + $i }
    $shadow = 'Offset: Bottom Right'; $half = 'Half Reflection: 4 point offset'; $glow = 'Glow: 8 point; Orange, Accent color 2'
    foreach ($s in $shadow, 'Inside: Center', 'Perspective: Below') { [void](New "Shadow $s"); Pick 'Shadow' $s }
    [void](New "Reflection $half"); Pick 'Reflection' $half
    [void](New "Glow $glow"); Pick 'Glow' $glow
    [void](New 'off Shadow'); Pick 'Shadow' $shadow; [void]$cur.Select(); Pick 'Shadow' 'None'
    [void](New 'off Reflection'); Pick 'Reflection' $half; [void]$cur.Select(); Pick 'Reflection' 'None'
    [void](New 'off Glow'); Pick 'Glow' $glow; [void]$cur.Select(); Pick 'Glow' 'None'
    [void](New 'off Transform')
    [void](New 'two on'); Pick 'Shadow' $shadow; [void]$cur.Select(); Pick 'Glow' $glow
    # WarpFormat numbers them otherwise than the menu; by the menu's names.
    foreach ($t in 'Arch', 'Arch: Down', 'Circle', 'Button', 'Square', 'Stop', 'Triangle: Up', 'Triangle: Down', 'Chevron: Up', 'Chevron: Down',
        'Ring: Inside', 'Ring: Outside', 'Arch: Warped', 'Arch: Warped Down', 'Warped Circle', 'Warped Button', 'Curve: Up', 'Curve: Down',
        'Warp Up', 'Warp Down', 'Wave: Down', 'Wave: Up', 'Double Wave: Down-Up', 'Double Wave: Up-Down', 'Inflate', 'Deflate', 'Inflate: Bottom',
        'Deflate: Bottom', 'Inflate: Top', 'Deflate: Top', 'Deflate: Top, Inflate: Bottom', 'Inflate: Middle, Deflate: Top and Bottom',
        'Fade: Right', 'Fade: Left', 'Fade: Up', 'Fade: Down', 'Slant: Up', 'Slant: Down', 'Cascade: Up', 'Cascade: Down') {
        [void](New "T $t"); Pick 'Transform' $t
    }
    Save 'wordart-applied.xlsx'

    # ---- Clear WordArt -----------------------------------------------------
    Book
    foreach ($i in 4, 6, 8) {
        (New "cleared $i").TextFrame2.WordArtformat = 30 + $i
        [void]$sheet.Range('A1').Select(); [void]$cur.Select()
        $low = Low
        $m = Again { ById $low 'TextStylesGallery' }
        Again { $m.GetCurrentPattern($EC).Expand() }; Start-Sleep -Milliseconds 1200
        $c = Again {
            $y = $null
            foreach ($o in @($m) + @(OwnWindows)) { if (-not $y) { $y = ByName $o 'Clear WordArt' } }
            if (-not $y) { throw 'no Clear WordArt' }
            $y
        }
        $c.GetCurrentPattern($IV).Invoke(); Start-Sleep -Milliseconds 700
    }
    Save 'wordart-cleared.xlsx'
} catch { "ERROR: $_ at line " + $_.InvocationInfo.ScriptLineNumber; throw } finally { Stop-OwnExcel $x }
