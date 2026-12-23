# Has Excel for Windows run a data tool (Subtotal, Remove Duplicates, Text
# to Columns, Advanced Filter, Consolidate, ...) over small sheets and
# prints each sheet as it was left, as a text fixture:
#
#   pwsh tools/oracle/windows/data-tools.ps1 -Cases tools/oracle/windows/subtotal-cases.txt `
#       > crates/zcel_core/tests/fixtures/subtotal.txt
#
# A case, apart from the next by an empty line, is
#   case <name>
#   set <cell> <input>     one line per cell, in order; \t and \n in it are
#                          a tab and a line break
#   other <cell> <input>   the same on a second sheet, Other
#   quote <cell> <text>    the text kept as text by an apostrophe, the
#                          cell's format left as it is
#   fmt <range> <format>   the number format of some cells, of Other's
#                          when it is Other!A1:B2
#   do <range> <command>   the command run on the range, as one of
#     Subtotal <column> <function> <column,...> <replace> <breaks> <below>
#     RemoveSubtotal
#     Group                  the range's rows (2:3) or columns (E:F)
#     ClearOutline           the whole sheet's
#     PageBreak              a manual one above the range
#     Hide                   the range's rows
#     RemoveDuplicates <column,...> <header>    1 yes, 2 no, 0 guess
#     TextToColumns <destination> delimited <qualifier> <consecutive>
#         <delimiter,...> [<column>:<type>,...]
#     TextToColumns <destination> fixed <offset>:<type>,...
#                            a qualifier is double, single or none; a
#                            delimiter tab, semicolon, comma, space or one
#                            other character; a type XlColumnDataType's.
#                            The types go to the columns in order,
#                            whatever numbers the delimited ones have.
#                            A minus at the end makes a number negative,
#                            as in the wizard. A last word
#                            read:<decimal>,<thousands>,<minus> gives the
#                            Advanced settings (comma, period, space or
#                            apostrophe; yes or no); without it they are
#                            period, comma and yes
#     AdvancedFilter inplace <criteria> <unique>
#     AdvancedFilter copy <criteria> <to> <unique>
#                            the criteria range, or - for none
#     ShowAll                Data > Clear
#     AutoFilter <column> <value>
#     Consolidate <function> <top> <left> <links> <range>,...
#                            into the range, by the labels of the top row
#                            and the left column or by position; a source
#                            is A1:B2, or Other!A1:B2 on the second sheet
# and is printed back followed by what Excel left:
#   error <message>        when the command raised one
#   = <cell> <formula>     each cell that is not empty, by rows
#   ~ <cell> <format>      each number format that is not General
#   rows <row>:<level> ... the rows in a group, from 1
#   cols <col>:<level> ... the columns
#   hidden <row> ...       the hidden rows
#   breaks <row> ...       the rows a manual page break is above
#   name <name> <range>    the names of the sheet an advanced filter leaves
#   filtered               the sheet is in filter mode
#   autofilter             it has an AutoFilter
#
# Only these commands run: a line of the file is never run as PowerShell.
#
# PowerShell 7 and a desktop Excel.
param([Parameter(Mandatory)][string] $Cases)
$ErrorActionPreference = 'Stop'
# The cases hold more than the console's code page does.
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -Namespace DataTools -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
$text = Get-Content $Cases -Raw

$Commands = 'Subtotal', 'RemoveSubtotal', 'Group', 'ClearOutline', 'PageBreak', 'Hide',
    'RemoveDuplicates', 'TextToColumns',
    'AdvancedFilter', 'ShowAll', 'AutoFilter', 'Consolidate'

# Runs one line of a case on the sheet.
function Invoke-Tool($ws, [string] $on, [string] $name, [string[]] $with) {
    $range = $ws.Range($on)
    switch -CaseSensitive ($name) {
        'Subtotal' {
            $totals = [object[]]@($with[2] -split ',' | ForEach-Object { [int]$_ })
            [void]$range.Subtotal([int]$with[0], [int]$with[1], $totals,
                $with[3] -eq 'true', $with[4] -eq 'true', [int]$with[5])
        }
        'RemoveSubtotal' { [void]$range.RemoveSubtotal() }
        'Group' { [void]$range.Group() }
        'ClearOutline' { [void]$ws.Cells.ClearOutline() }
        'PageBreak' { [void]$ws.HPageBreaks.Add($range) }
        'Hide' { $range.EntireRow.Hidden = $true }
        'RemoveDuplicates' {
            $columns = [object[]]@($with[0] -split ',' | ForEach-Object { [int]$_ })
            [void]$range.RemoveDuplicates($columns, [int]$with[1])
        }
        'AdvancedFilter' {
            $none = [Type]::Missing
            # Not from an `if` expression, which would take the range apart.
            $criteria = $none
            if ($with[1] -ne '-') { $criteria = $ws.Range($with[1]) }
            if ($with[0] -eq 'copy') {
                [void]$range.AdvancedFilter(2, $criteria, $ws.Range($with[2]), $with[3] -eq 'true')
            } else {
                [void]$range.AdvancedFilter(1, $criteria, $none, $with[2] -eq 'true')
            }
        }
        'AutoFilter' { [void]$range.AutoFilter([int]$with[0], $with[1]) }
        'Consolidate' {
            $sources = [object[]]@($with[4] -split ',' | ForEach-Object {
                $sheet, $cells = $ws, $_
                if ($_.StartsWith('Other!')) { $sheet, $cells = $ws.Parent.Worksheets.Item('Other'), $_.Substring(6) }
                "'$($sheet.Name)'!" + $sheet.Range($cells).Address($true, $true, -4150)
            })
            [void]$range.Consolidate($sources, [int]$with[0], $with[1] -eq 'true',
                $with[2] -eq 'true', $with[3] -eq 'true')
        }
        'ShowAll' { $ws.ShowAllData() }
        'TextToColumns' {
            $none = [Type]::Missing
            $to = $ws.Range($with[0])
            $signs = @{ comma = ','; period = '.'; space = ' '; apostrophe = "'" }
            $decimal, $thousands, $minus = '.', ',', $true
            if ($with[-1] -match '^read:(\w+),(\w+),(\w+)$') {
                $decimal, $thousands, $minus = $signs[$Matches[1]], $signs[$Matches[2]], ($Matches[3] -eq 'yes')
                $with = $with[0..($with.Count - 2)]
            }
            $types = $with[$with.Count - 1]
            $info = if ($types -match '^\d+:\d') {
                [object[]]@($types -split ',' | ForEach-Object { , [object[]]@($_ -split ':' | ForEach-Object { [int]$_ }) })
            } else { $none }
            if ($with[1] -eq 'fixed') {
                [void]$range.TextToColumns($to, 2, $none, $none, $none, $none, $none, $none,
                    $none, $none, $info, $decimal, $thousands, $minus)
            } else {
                $qualifier = @{ double = 1; single = 2; none = -4142 }[$with[2]]
                $by = @($with[4] -split ',')
                $other = @($by | Where-Object { $_.Length -eq 1 })
                [void]$range.TextToColumns($to, 1, $qualifier, $with[3] -eq 'true',
                    'tab' -in $by, 'semicolon' -in $by, 'comma' -in $by, 'space' -in $by,
                    $other.Count -gt 0, $(if ($other) { $other[0] } else { $none }), $info,
                    $decimal, $thousands, $minus)
            }
        }
    }
}

# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[DataTools.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    $blocks = ($text -replace "`r", '') -split "`n`n+" | Where-Object { $_.Trim() }
    foreach ($block in $blocks) {
        foreach ($old in @($wb.Worksheets | Where-Object { $_.Name -eq 'Other' })) { $old.Delete() }
        if ($block -match "(?m)^other ") { $wb.Worksheets.Add().Name = 'Other' }
        $ws = $wb.Worksheets.Add()
        $out = @()
        foreach ($line in ($block.Trim() -split "`n")) {
            if ($line.StartsWith('#')) { continue }
            $out += $line
            if ($line -match '^set (\S+) (.*)$') {
                $cell = $ws.Range($Matches[1])
                $entry = $Matches[2] -creplace '\\t', "`t" -creplace '\\n', "`n"
                if ($entry.StartsWith("'")) { $cell.NumberFormat = '@'; $cell.Value2 = $entry.Substring(1) }
                else { $cell.Formula = $entry }
            } elseif ($line -match '^other (\S+) (.*)$') {
                $wb.Worksheets.Item('Other').Range($Matches[1]).Formula = $Matches[2]
            } elseif ($line -match '^quote (\S+) (.*)$') {
                $ws.Range($Matches[1]).Value2 = "'" + $Matches[2]
            } elseif ($line -match '^fmt (\S+) (.*)$') {
                $sheet, $cells = $ws, $Matches[1]
                if ($cells.StartsWith('Other!')) { $sheet, $cells = $wb.Worksheets.Item('Other'), $cells.Substring(6) }
                $sheet.Range($cells).NumberFormat = $Matches[2]
            } elseif ($line -match '^do (\S+) (\w+) ?(.*)$') {
                $on, $name, $with = $Matches[1], $Matches[2], ($Matches[3] -split ' ')
                if ($name -cnotin $Commands) { throw "no command $name" }
                try {
                    Invoke-Tool $ws $on $name $with
                } catch {
                    $out += 'error ' + (($_.Exception.Message -replace '\s+', ' ').Trim())
                }
            }
        }
        $used = $ws.UsedRange
        $r0 = $used.Row; $c0 = $used.Column
        $nr = $used.Rows.Count; $nc = $used.Columns.Count
        for ($r = $r0; $r -lt $r0 + $nr; $r++) {
            for ($c = $c0; $c -lt $c0 + $nc; $c++) {
                $cell = $ws.Cells.Item($r, $c)
                $f = [string]$cell.Formula
                if ($f -ne '') {
                    $f = $f -replace "`t", '\t' -replace "`n", '\n'
                    $out += '= {0} {1}' -f $cell.Address($false, $false), $f
                }
            }
        }
        for ($r = $r0; $r -lt $r0 + $nr; $r++) {
            for ($c = $c0; $c -lt $c0 + $nc; $c++) {
                $cell = $ws.Cells.Item($r, $c)
                if ($cell.NumberFormat -ne 'General') {
                    $out += '~ {0} {1}' -f $cell.Address($false, $false), $cell.NumberFormat
                }
            }
        }
        $last = [Math]::Max($r0 + $nr + 2, 30)
        $rows = @(1..$last | Where-Object { $ws.Rows.Item($_).OutlineLevel -gt 1 } |
            ForEach-Object { "{0}:{1}" -f $_, ($ws.Rows.Item($_).OutlineLevel - 1) })
        $cols = @(1..30 | Where-Object { $ws.Columns.Item($_).OutlineLevel -gt 1 } |
            ForEach-Object { "{0}:{1}" -f $_, ($ws.Columns.Item($_).OutlineLevel - 1) })
        $hidden = @(1..$last | Where-Object { $ws.Rows.Item($_).Hidden })
        $breaks = @()
        foreach ($b in $ws.HPageBreaks) { if ($b.Type -eq -4135) { $breaks += $b.Location.Row } }
        if ($rows) { $out += 'rows ' + ($rows -join ' ') }
        if ($cols) { $out += 'cols ' + ($cols -join ' ') }
        if ($hidden) { $out += 'hidden ' + ($hidden -join ' ') }
        if ($breaks) { $out += 'breaks ' + ($breaks -join ' ') }
        foreach ($n in $ws.Names) {
            if ($n.Name -match '!(_FilterDatabase|Criteria|Extract)$') {
                $out += 'name {0} {1}' -f $Matches[1], ($n.RefersTo -replace '^.*!', '')
            }
        }
        if ($ws.FilterMode) { $out += 'filtered' }
        if ($ws.AutoFilterMode) { $out += 'autofilter' }
        ($out -join "`n") + "`n"
    }
    $wb.Close($false)
} finally {
    try { $x.Quit() } catch {}
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
    Start-Sleep -Seconds 2
    $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
}
