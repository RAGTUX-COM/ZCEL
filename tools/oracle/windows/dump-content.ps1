# Prints the charts, threaded comments, notes, AutoFilter conditions,
# sparkline groups and pivot tables Excel sees in each file.
param([Parameter(ValueFromRemainingArguments)] [string[]] $Files)
$types = @{ 51 = 'Column'; 57 = 'Bar'; 4 = 'Line'; 5 = 'Pie'; -4169 = 'Scatter'; 1 = 'Area'; 65 = 'LineMarkers' }
# A colour as Excel's automation gives it (BGR) written as RRGGBB.
function Rgb([int] $c) { "{0:X2}{1:X2}{2:X2}" -f ($c -band 0xFF), (($c -shr 8) -band 0xFF), (($c -shr 16) -band 0xFF) }
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
# A file whose pivot tables refresh on opening keeps Excel busy for a
# while: it rejects calls until it is done, and its cells may still be
# filling in. Calls are tried again, and a file is read until two reads
# agree.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 200; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
try {
    foreach ($f in $Files) {
        $wb = Busy { $x.Workbooks.Open($f, 0, $true) }
        $lines = $null
        for ($try = 0; $try -lt 20; $try++) {
            $read = Busy {
                @(& {
                    foreach ($ws in $wb.Worksheets) {
                        $cos = $ws.ChartObjects()
                        for ($i = 1; $i -le $cos.Count; $i++) {
                            $ch = $cos.Item($i).Chart
                            $t = $types[[int]$ch.ChartType]; if (-not $t) { $t = $ch.ChartType }
                            $title = if ($ch.HasTitle) { $ch.ChartTitle.Text } else { '-' }
                            $sc = $ch.SeriesCollection()
                            $series = for ($s = 1; $s -le $sc.Count; $s++) { $sc.Item($s).Formula }
                            "  [$($ws.Name)] chart $i '$($cos.Item($i).Name)': $t, title=$title, legend=$($ch.HasLegend)"
                            $series | ForEach-Object { "      $_" }
                        }
                        $tcs = $ws.CommentsThreaded
                        for ($i = 1; $i -le $tcs.Count; $i++) {
                            $tc = $tcs.Item($i)
                            "  [$($ws.Name)] thread $($tc.Parent.Address($false,$false)) by $($tc.Author.Name): '$($tc.Text())' resolved=$($tc.Resolved)"
                            $rs = $tc.Replies
                            for ($r = 1; $r -le $rs.Count; $r++) {
                                "      reply by $($rs.Item($r).Author.Name): '$($rs.Item($r).Text())'"
                            }
                        }
                        $ns = $ws.Comments
                        for ($i = 1; $i -le $ns.Count; $i++) {
                            $n = $ns.Item($i)
                            $txt = ($n.Text() -replace "`r?`n", ' / ')
                            if ($txt.Length -gt 70) { $txt = $txt.Substring(0, 70) + '...' }
                            "  [$($ws.Name)] note $($n.Parent.Address($false,$false)) by $($n.Author): '$txt'"
                        }
                        # Each pivot table as Excel shows it once open (and refreshed,
                        # for a file that asks), its filters included, a line a row.
                        $pts = $ws.PivotTables()
                        for ($i = 1; $i -le $pts.Count; $i++) {
                            $pt = $pts.Item($i)
                            $r = $pt.TableRange2
                            "  [$($ws.Name)] pivot '$($pt.Name)' $($r.Address($false,$false))"
                            for ($row = 1; $row -le $r.Rows.Count; $row++) {
                                $cells = for ($col = 1; $col -le $r.Columns.Count; $col++) { $r.Cells($row, $col).Text }
                                "      " + ($cells -join ' | ')
                            }
                        }
                        # The AutoFilter's conditions as Excel read them, and the rows hidden.
                        if ($ws.AutoFilterMode) {
                            $fs = $ws.AutoFilter.Filters
                            for ($i = 1; $i -le $fs.Count; $i++) {
                                $flt = $fs.Item($i)
                                if (-not $flt.On) { continue }
                                $c1 = try { $flt.Criteria1 } catch { '-' }
                                $c2 = try { $flt.Criteria2 } catch { '-' }
                                "  [$($ws.Name)] filter column $i`: operator=$($flt.Operator) criteria1=$c1 criteria2=$c2"
                            }
                            $hidden = @(foreach ($r in $ws.AutoFilter.Range.Rows) { if ($r.Hidden) { $r.Row } })
                            "  [$($ws.Name)] hidden rows: $($hidden -join ',')"
                        }
                        # Sparkline groups, each with the options Excel read for it.
                        $groups = $ws.Cells.SparklineGroups
                        for ($i = 1; $i -le $groups.Count; $i++) {
                            $g = $groups.Item($i)
                            $p = $g.Points
                            $shown = @('Markers', 'Highpoint', 'Lowpoint', 'Firstpoint', 'Lastpoint', 'Negative') |
                                Where-Object { $p.$_.Visible } | ForEach-Object { "${_}:$(Rgb $p.$_.Color.Color)" }
                            $v = $g.Axes.Vertical; $h = $g.Axes.Horizontal
                            $min = $v.MinScaleType; if ($min -eq 3) { $min = "custom $($v.CustomMinScaleValue)" }
                            $max = $v.MaxScaleType; if ($max -eq 3) { $max = "custom $($v.CustomMaxScaleValue)" }
                            "  [$($ws.Name)] sparklines $($g.Location.Address($false,$false)) reading $($g.SourceData): type=$($g.Type) dates=$($g.DateRange) series=$(Rgb $g.SeriesColor.Color) weight=$($g.LineWeight)"
                            "      points=$($shown -join ',') min=$min max=$max axis=$($h.Axis.Visible) rtl=$($h.RightToLeftPlotOrder) empty=$($g.DisplayBlanksAs) hidden=$($g.DisplayHidden)"
                        }
                    }
                })
            }
            if ($null -ne $lines -and ($read -join "`n") -eq ($lines -join "`n")) { break }
            $lines = $read
            Start-Sleep -Milliseconds 500
        }
        "== " + (Split-Path $f -Leaf)
        $lines
        Busy { $wb.Close($false) }
    }
} finally { Stop-OwnExcel $x }
