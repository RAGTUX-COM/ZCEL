# Has Excel for Windows open delimited text with a type for each column
# (Workbooks.OpenText) and prints the cells it makes, as a text fixture:
#
#   pwsh tools/oracle/windows/open-text.ps1 -Cases tools/oracle/windows/open-text-cases.txt `
#       > crates/zcel_io/tests/fixtures/delimited/open-text.txt
#
# A case, apart from the next by an empty line, is
#   case <name>
#   open <decimal> <thousands> <column>:<type>,...
#                          the separators as characters; a type is
#                          XlColumnDataType's
#   text <line>            the lines of the file, split at semicolons
# and is printed back followed by the cells that are not empty:
#   = <cell> <kind> <value>     number, text, bool or formula
#   ~ <cell> <format>           each number format that is not General
#
# PowerShell 7 and a desktop Excel.
param([Parameter(Mandatory)][string] $Cases)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -Namespace OpenText -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
$text = Get-Content $Cases -Raw
$folder = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
[void](New-Item -ItemType Directory $folder)
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[OpenText.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false
try {
    $count = 0
    foreach ($block in (($text -replace "`r", '') -split "`n`n+" | Where-Object { $_.Trim() })) {
        $lines = $block.Trim("`n") -split "`n" | Where-Object { -not $_.StartsWith('#') }
        $open = ($lines | Where-Object { $_.StartsWith('open ') }).Substring(5) -split ' '
        $info = [object[]]@($open[2] -split ',' | ForEach-Object { , [object[]]@($_ -split ':' | ForEach-Object { [int]$_ }) })
        $file = Join-Path $folder "case$((++$count)).txt"
        [IO.File]::WriteAllLines($file, [string[]]@($lines | Where-Object { $_.StartsWith('text ') } |
                ForEach-Object { $_.Substring(5) }))
        # By name: some of the arguments between cannot be left out by place.
        $with = [ordered]@{
            Filename = $file; Origin = 65001; StartRow = 1; DataType = 1; TextQualifier = 1
            Semicolon = $true; FieldInfo = $info; DecimalSeparator = $open[0]
            ThousandsSeparator = $open[1]; TrailingMinusNumbers = $true
        }
        [void]$x.Workbooks.GetType().InvokeMember('OpenText', 'InvokeMethod', $null, $x.Workbooks,
            [object[]]@($with.Values), $null, $null, [string[]]@($with.Keys))
        $wb = $x.ActiveWorkbook
        $formats = @()
        foreach ($cell in $wb.Worksheets.Item(1).UsedRange.Cells) {
            $at = $cell.Address($false, $false)
            $value = $cell.Value2
            if ($cell.HasFormula) { $lines += "= $at formula $($cell.Formula)" }
            elseif ($value -is [string]) { $lines += "= $at text $value" }
            elseif ($value -is [bool]) { $lines += "= $at bool $value" }
            elseif ($null -ne $value) { $lines += "= $at number $($cell.Formula)" }
            if ($cell.NumberFormat -ne 'General') { $formats += "~ $at $($cell.NumberFormat)" }
        }
        (@($lines) + $formats -join "`n") + "`n"
        $wb.Close($false)
    }
} finally {
    try { $x.Quit() } catch {}
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
    Remove-Item -Recurse -Force $folder
    Start-Sleep -Seconds 2
    $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
}
