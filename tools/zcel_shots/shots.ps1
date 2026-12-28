# Pictures zcel's window as a script of steps leaves it, on a private desktop
# that nobody sees. README.md beside this says how to write one.
#   pwsh shots.ps1 -Steps dialogs.txt [-Book book.xlsx] [-Theme dark]
#       [-Scale 150] [-Size 1366x768] [-Out dir] [-Exe zcel.exe] [-Seconds 90]
#
# Each part of the script (`== name`) gets a zcel of its own, so that what one
# leaves open is not in the picture of the next.
param(
    [Parameter(Mandatory)][string] $Steps,
    [string] $Book = '',
    [string] $Theme = 'light',
    [int] $Scale = 100,
    [string] $Size = '1366x768',
    [string] $Out = (Join-Path ([IO.Path]::GetTempPath()) 'zcel-shots'),
    [string] $Exe = (Join-Path $PSScriptRoot '..\..\target\debug\zcel.exe'),
    [int] $Seconds = 90
)
$ErrorActionPreference = 'Stop'
$full = { param($path) $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($path) }
$Out = & $full $Out
for ($at = $Out; $at; $at = Split-Path $at) {
    if (Test-Path -LiteralPath (Join-Path $at '.git')) { throw "pictures show paths and names, and $at is a repository: choose another -Out" }
}
if (-not (Test-Path -LiteralPath $Exe)) { throw "no $Exe`: cargo build --locked -p zcel --features shots" }
$Exe = (Resolve-Path -LiteralPath $Exe).ProviderPath
$work = Join-Path $Out ('run-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $work | Out-Null

# The parts, each with the settings it changes before its first step.
$parts = [Collections.Generic.List[object]]::new()
$new = { param($name) @{ name = $name; book = $Book; theme = $Theme; env = @(); steps = [Collections.Generic.List[string]]::new() } }
$part = & $new ([IO.Path]::GetFileNameWithoutExtension($Steps))
foreach ($line in Get-Content -LiteralPath $Steps) {
    if ($line -match '^==\s*([\w-]+)\s*$') {
        if ($part.steps.Count) { $parts.Add($part) }
        $part = & $new $Matches[1]
    } elseif ($line -match '^book\s+(.+)$') { $part.book = $Matches[1]
    } elseif ($line -match '^theme\s+(\w+)\s*$') { $part.theme = $Matches[1]
    } elseif ($line -match '^env\s+(ZCEL_\w+=.*)$') { $part.env += $Matches[1]
    } elseif ($line.Trim() -and $line -notmatch '^#') { $part.steps.Add($line) }
}
if ($part.steps.Count) { $parts.Add($part) }
if (-not $parts.Count) { throw "$Steps has no steps" }

$list = foreach ($part in $parts) {
    $folder = Join-Path $work $part.name
    New-Item -ItemType Directory $folder | Out-Null
    # A copy, so that no step can change the workbook itself.
    $copy = ''
    if ($part.book) {
        $from = & $full $part.book
        $copy = Join-Path $folder (Split-Path $from -Leaf)
        Copy-Item -LiteralPath $from $copy
    }
    $script = Join-Path $folder 'steps.txt'
    # Of two sizes or scales the later counts, so a part's own win.
    Set-Content -LiteralPath $script (@("scale $Scale", "size $($Size -replace 'x', ' ')") + $part.steps)
    @{ name = $part.name; folder = $folder; steps = $script; book = $copy; theme = $part.theme; env = $part.env }
}
$json = Join-Path $work 'parts.json'
ConvertTo-Json @($list) -Depth 4 | Set-Content -LiteralPath $json
$log = Join-Path $work 'log.txt'
$quote = { param($text) "'" + $text.Replace("'", "''") + "'" }
$desk = Join-Path $PSScriptRoot '..\excel_equation\rundesk.ps1'
try {
    & $desk -Script (Join-Path $PSScriptRoot 'on-desk.ps1') -Log $log -Seconds (($Seconds + 20) * $parts.Count + 30) `
        -ScriptArgs "-Parts $(& $quote $json) -Exe $(& $quote $Exe) -Out $(& $quote $Out) -Seconds $Seconds" | Out-Null
} finally {
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log }
    # The settings, recovery copies and copied workbooks of the runs.
    Remove-Item -Recurse -Force -LiteralPath $work -Confirm:$false
}
"pictures in $Out"
