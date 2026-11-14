# Prints the charts, threaded comments and notes Excel sees in each file.
param([Parameter(ValueFromRemainingArguments)] [string[]] $Files)
$types = @{ 51 = 'Column'; 57 = 'Bar'; 4 = 'Line'; 5 = 'Pie'; -4169 = 'Scatter'; 1 = 'Area'; 65 = 'LineMarkers' }
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
try {
    foreach ($f in $Files) {
        $wb = $x.Workbooks.Open($f, 0, $true)
        "== " + (Split-Path $f -Leaf)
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
        }
        $wb.Close($false)
    }
} finally { $x.Quit() }
