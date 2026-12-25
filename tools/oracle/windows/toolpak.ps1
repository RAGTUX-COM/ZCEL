# Runs the cases of toolpak-cases.txt through Excel's Analysis ToolPak and
# writes what each left in the sheet (cells, formats, borders, charts, and
# what it said when it refused) to
# crates/zcel_core/src/toolpak/toolpak-cases.txt.
#
# The add-in is loaded for the session only: its XLL is registered and its
# macro book opened as a file, so its `Installed` flag, which is the user's
# setting, is neither read nor written. toolpak-watch.ps1 answers the
# boxes the tools put up and logs what they said.
param(
    [string] $Cases = "$PSScriptRoot\toolpak-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\src\toolpak\toolpak-cases.txt",
    [string] $Only = '',
    [int] $Seconds = 900
)
. "$PSScriptRoot\own-excel.ps1"
Assert-OnScreen 'opens dialogs of Excel, which stand on the desktop though Excel is hidden'
$missing = [Type]::Missing
$log = [IO.Path]::GetTempFileName()
$lines = [Collections.Generic.List[string]]::new()

function Read-Token([string] $token, $sheet) {
    if ($token -eq '-') { return $missing }
    if ($token -eq 'TRUE') { return $true }
    if ($token -eq 'FALSE') { return $false }
    if ($token -match '^"(.*)"$') { return $Matches[1] }
    if ($token -match '^-?[\d.]+(E-?\d+)?$') { return [double]::Parse($token, [Globalization.CultureInfo]::InvariantCulture) }
    if ($token -match '!') { return , $sheet.Application.Range($token) }
    return , $sheet.Range($token)
}

# The filled cells of a sheet: address to value, a formula before its value.
function Read-Cells($sheet) {
    $used = $sheet.UsedRange
    $cells = [ordered] @{}
    $rows = $used.Rows.Count; $cols = $used.Columns.Count
    $top = $used.Row; $left = $used.Column
    $values = $used.Value2; $formulas = $used.Formula
    foreach ($r in 1..$rows) {
        foreach ($c in 1..$cols) {
            $one = $rows * $cols -eq 1
            $value = if ($one) { $values } else { $values[$r, $c] }
            $formula = if ($one) { $formulas } else { $formulas[$r, $c] }
            $text = Format-OracleValue $value
            if ("$formula".StartsWith('=')) { $text = "$formula`t$text" }
            if ($text -ne '') { $cells["$(Get-ColumnName ($left + $c - 1))$($top + $r - 1)"] = $text }
        }
    }
    $cells
}

function Get-ColumnName([int] $n) {
    $name = ''
    while ($n -gt 0) { $name = [char] (65 + ($n - 1) % 26) + $name; $n = [Math]::Floor(($n - 1) / 26) }
    $name
}

# How the cells look, read at once from the sheet as XML Spreadsheet.
function Read-Looks($sheet) {
    $used = $sheet.UsedRange
    [xml] $xml = $used.Value(11)
    $styles = @{}
    foreach ($style in $xml.Workbook.Styles.Style) {
        $looks = @()
        if ($style.NumberFormat.Format) { $looks += "format=$($style.NumberFormat.Format)" }
        if ($style.Interior.Color) { $looks += "fill=$($style.Interior.Color)" }
        if ($style.Font.Italic) { $looks += 'italic' }
        if ($style.Font.Bold) { $looks += 'bold' }
        if ($style.Alignment.Horizontal) { $looks += "align=$($style.Alignment.Horizontal)" }
        foreach ($edge in 'Top', 'Bottom', 'Left', 'Right') {
            $border = $style.Borders.Border | Where-Object Position -EQ $edge
            if ($border) { $looks += "$($edge.ToLower())=$($border.LineStyle)/$($border.Weight)" }
        }
        $styles[$style.ID] = $looks -join ' '
    }
    $found = [ordered] @{}
    $table = @($xml.Workbook.Worksheet)[0].Table
    $row = 0
    foreach ($line in $table.Row) {
        $row = if ($line.Index) { [int] $line.Index } else { $row + 1 }
        $col = 0
        foreach ($cell in $line.Cell) {
            if ($null -eq $cell) { continue }
            $col = if ($cell.Index) { [int] $cell.Index } else { $col + 1 }
            if ($cell.StyleID -and $styles[$cell.StyleID]) { $found["$(Get-ColumnName ($used.Column + $col - 1))$($used.Row + $row - 1)"] = $styles[$cell.StyleID] }
        }
    }
    $found
}

function Write-Sheet($sheet, $before) {
    $cells = Read-Cells $sheet
    foreach ($at in $cells.Keys) { if ($before[$at] -ne $cells[$at]) { $lines.Add("= $at`t$($cells[$at])") } }
    foreach ($at in $before.Keys) { if (-not $cells.Contains($at)) { $lines.Add("= $at`t") } }
    $looks = Read-Looks $sheet
    foreach ($at in $looks.Keys) { $lines.Add("~ $at $($looks[$at])") }
    $widths = foreach ($col in 1..30) { $wide = $sheet.Columns($col).ColumnWidth; if ($wide -ne $sheet.StandardWidth) { "$col=$wide" } }
    if ($widths) { $lines.Add("widths $($widths -join ' ')") }
    foreach ($holder in $sheet.ChartObjects()) {
        $c = $holder.Chart
        $lines.Add("chart type=$($c.ChartType) at=$($holder.TopLeftCell.Address($false,$false)) left=$($holder.Left) top=$($holder.Top) width=$($holder.Width) height=$($holder.Height) legend=$(if ($c.HasLegend) { $c.Legend.Position }) style=$($c.ChartStyle) name=$($holder.Name)")
        if ($c.HasTitle) { $lines.Add("  title $($c.ChartTitle.Text)") }
        foreach ($axis in @(1, 1), @(2, 1), @(2, 2)) {
            try {
                if ($c.HasAxis($axis[0], $axis[1])) {
                    $a = $c.Axes($axis[0], $axis[1])
                    $said = if ($a.HasTitle) { $a.AxisTitle.Text } else { '' }
                    $lines.Add("  axis $($axis[0])/$($axis[1]) grid=$($a.HasMajorGridlines) $said")
                }
            } catch {}
        }
        foreach ($series in $c.SeriesCollection()) {
            $lines.Add("  series type=$($series.ChartType) group=$($series.AxisGroup) marker=$(try { $series.MarkerStyle } catch {}) line=$(try { $series.Format.Line.Visible } catch {}) $($series.Formula)")
        }
        try { $lines.Add("  gap $($c.ChartGroups(1).GapWidth)") } catch {}
    }
}

$x = Start-OwnExcel -Seconds $Seconds
$watch = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-File', "$PSScriptRoot\toolpak-watch.ps1", $OwnExcelPid, $log, $Seconds
try {
    $library = Join-Path $x.LibraryPath 'ANALYSIS'
    if (-not $x.RegisterXLL("$library\ANALYS32.XLL")) { throw 'the ToolPak did not load' }
    $x.AutomationSecurity = 1
    $holder = $x.Workbooks.Add()
    $addin = $x.Workbooks.Open("$library\ATPVBAEN.XLAM")
    $addin.RunAutoMacros(1)
    $book = $null
    $data = @{}
    foreach ($line in [IO.File]::ReadAllLines($Cases)) {
        if ($line -eq '' -or $line.StartsWith('#')) { continue }
        $word, $rest = $line -split ' ', 2
        if ($word -eq 'case') { $name = $rest; $skip = $Only -and $name -notmatch $Only }
        if ($word -eq 'data') {
            $name, $rest = $rest -split ' ', 2
            $data[$name] = $rest
            continue
        }
        if ($skip) { continue }
        switch ($word) {
            'case' {
                if ($book) { $book.Close($false) }
                # What is known so far, should the run be cut short.
                [IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), ($lines -join "`n") + "`n")
                $book = $x.Workbooks.Add()
                while ($book.Worksheets.Count -gt 1) { $book.Worksheets(2).Delete() }
                $sheet = $book.Worksheets(1)
                $lines.Add("case $name")
            }
            # col A1 1 2 _ "x" : inputs down from a cell; `row` goes across;
            # `use NAME` stands for a list named before with `data`.
            { $_ -in 'col', 'row' } {
                $at, $rest = $rest -split ' ', 2
                if ($rest -match '^use (.*)$') { $rest = $data[$Matches[1]] }
                $cell = $sheet.Range($at)
                foreach ($text in $rest -split ' ') {
                    if ($text -ne '_') { $cell.Formula = $text.Replace('~', ' '); $lines.Add("set $($cell.Address($false, $false))`t$($text.Replace('~', ' '))") }
                    $cell = if ($word -eq 'col') { $cell.Offset(1, 0) } else { $cell.Offset(0, 1) }
                }
            }
            'format' {
                $at, $code = $rest -split ' ', 2
                $sheet.Range($at).NumberFormat = $code
                $lines.Add("format $at $code")
            }
            # Cells formatted in every way the tools have a say in or might.
            'paint' {
                $cells = $sheet.Range($rest)
                $cells.NumberFormat = '0.00'
                $cells.Interior.Color = 0x00FFFF
                $cells.Font.Bold = $true
                $cells.HorizontalAlignment = -4152
                $cells.Borders(7).LineStyle = 1
                $lines.Add("paint $rest")
            }
            'sheet' {
                $other = $book.Worksheets.Add([Type]::Missing, $sheet)
                $other.Name = $rest
                $lines.Add("sheet $rest")
            }
            'run' {
                $lines.Add("run $rest")
                $macro, $given = $rest -split ' '
                $before = Read-Cells $sheet
                $said = @(Get-Content $log).Count
                $sheets = @($book.Sheets | ForEach-Object Name)
                $books = @($x.Workbooks | ForEach-Object Name)
                [void] $sheet.Activate()
                $call = @("ATPVBAEN.XLAM!$macro") + @($given | ForEach-Object { $t = Read-Token $_ $sheet; , $t })
                try { [void] $x.GetType().InvokeMember('Run', 'InvokeMethod', $null, $x, $call) } catch { $lines.Add("failed $($_.Exception.InnerException.Message)") }
                Start-Sleep -Milliseconds 50
                foreach ($heard in @(Get-Content $log | Select-Object -Skip $said)) { $lines.Add("! $heard") }
                Write-Sheet $sheet $before
                foreach ($s in $book.Sheets) {
                    if ($s.Name -notin $sheets -or ($s.Name -ne $sheet.Name -and $s.UsedRange.Count -gt 1)) { $lines.Add("sheet $($s.Name) at $($s.Index)"); Write-Sheet $s @{} }
                }
                foreach ($w in @($x.Workbooks)) {
                    if ($w.Name -notin $books) {
                        $lines.Add("book sheets=$($w.Sheets.Count)")
                        Write-Sheet $w.Worksheets(1) @{}
                        $w.Close($false)
                    }
                }
                if ($lines[-1] -match '^!') { $addin.RunAutoMacros(1) }
            }
            default { throw "what is $line" }
        }
    }
} finally {
    Stop-OwnExcel $x
    try { Stop-Process -Id $watch.Id -Force -Confirm:$false -ErrorAction SilentlyContinue } catch {}
    [IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), ($lines -join "`n") + "`n")
    Remove-Item $log -Confirm:$false
}
