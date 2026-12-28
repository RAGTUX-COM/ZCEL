# Tries what rundesk.ps1 makes of its -ScriptArgs: arguments reach the script
# as they were written, and anything that would run a second command is refused
# before a process is started. Needs no Excel and shows no window: the
# scripts it runs only write files into -Dir, and so would each second command.
#   pwsh tools/excel_equation/test-rundesk.ps1 -Dir <a scratch folder>
param([Parameter(Mandatory)][string] $Dir)
$ErrorActionPreference = 'Stop'
$null = New-Item -ItemType Directory -Force $Dir
$Dir = (Resolve-Path -LiteralPath $Dir).ProviderPath
$script = Join-Path $Dir 'say.ps1'
$log = Join-Path $Dir 'say.log'
$mark = Join-Path $Dir 'second.txt'
Set-Content -LiteralPath $script 'param([string[]] $Files, [switch] $Also) ($Files -join "+") + " $Also"'
$failed = 0
function Try-Arguments([string] $Arguments, [string] $Expected) {
    Remove-Item -LiteralPath $log, $mark -ErrorAction Ignore
    $said = try {
        & "$PSScriptRoot\rundesk.ps1" -Script $script -Log $log -Seconds 60 -ScriptArgs $Arguments | Out-Null
        (Get-Content -Raw -LiteralPath $log).Trim()
    } catch { if ("$_" -like '*Nothing was run*') { 'refused' } else { "$_" } }
    if (Test-Path -LiteralPath $mark) { $said += ', and a second command ran' }
    if ($Expected -eq 'refused' -and (Test-Path -LiteralPath $log)) { $said += ', and the script ran' }
    $ok = $said -ceq $Expected
    if (-not $ok) { $script:failed++ }
    '{0}  {1}  ->  {2}' -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $Arguments, $said
}
$second = "Set-Content '$($mark.Replace("'", "''"))' 1"
foreach ($bad in @(
        "a.xls; $second", "a.xls`n$second", "a.xls | ForEach-Object { $second }", "a.xls && $second", "a.xls || $second",
        "a.xls & $second", "(& { $second })", "`$($second)", "`"`$($second)`"", "@($second)", "{ $second }", "a.xls # b.xls",
        "--% a.xls", "a.xls > '$($mark.Replace("'", "''"))'", "a.xls }; $second; & {", "'a.xls", "a.xls;", "a.xls`n", 'a.xls|')) {
    Try-Arguments $bad 'refused'
}
Try-Arguments '' 'False'
Try-Arguments 'a.xls, b.xls -Also' 'a.xls+b.xls True'
Try-Arguments "-Files 'a;b.xls', 'c|d,e & (f)#.xls' -Also:`$false" 'a;b.xls+c|d,e & (f)#.xls False'
Try-Arguments "-Files 'C:\it''s here\a.xls', -5" "C:\it's here\a.xls+-5 False"
if ($failed) { throw "$failed failed" }
'all as they should be'
