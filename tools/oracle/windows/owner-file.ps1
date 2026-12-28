# Tries whether Excel for Windows and zcel see that the other has a workbook
# open, by the lock on the file and the owner file (`~$Book.xlsx`) beside it
# (crates/zcel_io/src/owner_file.rs). Excel has to be shown, so run it on a
# private desktop, with zcel's side built first:
#
#     cargo build -p zcel_io --example hold_file
#     pwsh tools/excel_equation/rundesk.ps1 -Script C:\full\path\owner-file.ps1 -Log C:\scratch\owner.log -ScriptArgs:"-Dir C:\scratch\owner -Hold C:\full\path\hold_file.exe"
#
# -Dir is an empty folder of the script's own, which may also be given by a
# server's name (\\localhost\C$\...). An owner file holds the user name of
# Excel, so none of them is kept, and the log says only whether the name
# is right.
param([Parameter(Mandatory)][string] $Dir, [Parameter(Mandatory)][string] $Hold)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

[void] [IO.Directory]::CreateDirectory($Dir)
$book = Join-Path $Dir 'Owner.xlsx'
$owner = Join-Path $Dir '~$Owner.xlsx'

function Test-Owner { Test-Path -LiteralPath $owner }

# zcel's side: its first line, and the process, which has the file until its
# input is closed.
function Start-Holder([string[]] $More) {
    $info = [Diagnostics.ProcessStartInfo]::new($Hold)
    foreach ($a in @($book, 'Zcel User') + $More) { if ($a) { $info.ArgumentList.Add($a) } }
    $info.RedirectStandardInput = $info.RedirectStandardOutput = $true
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $p = [Diagnostics.Process]::Start($info)
    $said = @()
    do { $line = $p.StandardOutput.ReadLine(); $said += $line } while ($line -and $line -like 'saved*')
    @{ Process = $p; Said = $said -join '; ' }
}
function Stop-Holder($h) { $h.Process.StandardInput.Close(); [void] $h.Process.WaitForExit(5000) }

function Get-NameIn([string] $path) {
    $f = [IO.FileStream]::new($path, 'Open', 'Read', 'ReadWrite, Delete')
    try { $b = [byte[]]::new($f.Length); [void] $f.Read($b, 0, $b.Length) } finally { $f.Dispose() }
    "$($b.Length) bytes, " + [Text.Encoding]::Unicode.GetString($b, 57, 2 * [BitConverter]::ToUInt16($b, 55))
}

$x = Start-OwnExcel -Seconds 300 -PrivateDesktop
try {
    "Excel $($x.Version) build $($x.Build)"
    $user = $x.UserName
    $w = $x.Workbooks.Add()
    $w.RemovePersonalInformation = $true
    $w.Sheets(1).Range('A1').Value2 = 1
    $w.SaveAs($book, 51)
    $h = Start-Holder
    "Excel has it, zcel finds it: $($h.Said.Replace($user, '<the user name>'))"
    $w.Close($false)
    "closed in Excel, owner file there: $(Test-Owner)"

    foreach ($more in @(), @('save')) {
        $h = Start-Holder $more
        "zcel has it: $($h.Said); owner file: $(Get-NameIn $owner)"
        $w = $x.Workbooks.Open($book)
        "Excel opens it read-only: $($w.ReadOnly), A1 is $($w.Sheets(1).Range('A1').Value2)"
        $w.Close($false)
        "owner file there after Excel closed it: $(Test-Owner)"
        Stop-Holder $h
        "zcel let go, owner file there: $(Test-Owner)"
    }

    $h = Start-Holder
    $h.Process.Kill(); [void] $h.Process.WaitForExit(5000)
    "zcel's process ended by force, owner file there: $(Test-Owner)"
    $w = $x.Workbooks.Open($book)
    "Excel opens it read-only: $($w.ReadOnly)"
    $w.Close($false)
} finally { Stop-OwnExcel $x }
