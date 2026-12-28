# What Excel's Quick Analysis offers for the cells of quick-analysis-cases.txt
# and what its totals write: the callout is opened with QuickAnalysis.Show,
# read through UI Automation and its choices pressed through it. It takes no
# focus and no clipboard. Run it on a desktop of its own:
#
#     pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/quick-analysis.ps1 -Log quick.log -Seconds 1800
#
# writes crates/zcel_core/tests/oracle/quick_analysis.txt, one line per case:
#   name | cells | selection | offer => Data Bars, Color Scale ... | 10
#   name | cells | selection | total 0 => A5=Sum ; B5==SUM(B2:B4) | General
# which crates/zcel_core/tests/quick_analysis_oracle.rs compares with zcel.
# The callout only opens in a window that is on the desktop.
param(
    [string] $Cases = "$PSScriptRoot\quick-analysis-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\quick_analysis.txt"
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace QuickOracle -Name User32 -MemberDefinition '
public delegate bool Each(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr l);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
public static System.Collections.Generic.List<IntPtr> Of(uint pid) {
    var found = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found;
}'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 1700 -PrivateDesktop
$ExcelPid = $OwnExcelPid

$Element = [Windows.Automation.AutomationElement]
function Find-All($root, $scope, $type) {
    $root.FindAll($scope, (New-Object Windows.Automation.PropertyCondition($Element::ControlTypeProperty, $type)))
}

# The callout, or nothing while there is none. The tree of UI Automation
# has no root on a private desktop: the windows are gone through.
function Get-Callout {
    foreach ($handle in [QuickOracle.User32]::Of($ExcelPid)) {
        $window = $Element::FromHandle($handle)
        if ($window.Current.ClassName -eq 'MsoCommandBar' -and $window.Current.Name -eq 'Analysis Lens') { return $window }
    }
}

# The choices of a page: 1 is Formatting, 3 Totals.
function Get-Choices($page) {
    foreach ($try in 1..3) {
        try { $x.QuickAnalysis.Show($page) } catch { return }
        foreach ($i in 1..25) {
            Start-Sleep -Milliseconds 100
            $callout = Get-Callout
            if ($callout) {
                Start-Sleep -Milliseconds 400
                return Find-All $callout 'Descendants' ([Windows.Automation.ControlType]::ListItem)
            }
        }
    }
}

try {
    Show-OwnExcel $x
    $x.WindowState = -4143
    $x.Left = 0; $x.Top = 0; $x.Width = 1100; $x.Height = 700
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    $lines = @("# Written by tools/oracle/windows/quick-analysis.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($case in Get-Content -Encoding utf8 $Cases) {
        if (-not $case -or $case.StartsWith('#')) { continue }
        $name, $cells, $selection, $ask = $case.Split('|') | ForEach-Object { $_.Trim() }
        while ($s.ListObjects.Count) { $s.ListObjects.Item(1).Delete() }
        [void]$s.Cells.Clear()
        $tokens = $cells.Split(' ', [StringSplitOptions]::RemoveEmptyEntries)
        $given = @{}
        foreach ($token in $tokens | Where-Object { -not $_.StartsWith('table:') }) {
            $at, $text = $token.Split('=', 2)
            $s.Range($at).Formula = $text
            $given[$at] = $s.Range($at).Formula2
        }
        foreach ($token in $tokens | Where-Object { $_.StartsWith('table:') }) {
            $list = $s.ListObjects.Add(1, $s.Range($token.Substring(6)), [Type]::Missing, 1)
            $list.Name = "Quick$($lines.Count)"
        }
        [void]$s.Range($selection).Select()
        if ($ask -eq 'offer') {
            $formats = @(Get-Choices 1 | ForEach-Object { $_.Current.Name })
            $totals = if ($formats) { @(Get-Choices 3).Count } else { 0 }
            $result = "$($formats -join ', ') | $totals"
        } else {
            $choices = @(Get-Choices 3)
            $choices[[int]$ask.Substring(6)].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
            Start-Sleep -Milliseconds 700
            $wrote = @(); $format = ''
            foreach ($cell in $s.UsedRange.Cells) {
                $at = $cell.Address($false, $false)
                if ($cell.Formula2 -eq '' -or $given[$at] -eq $cell.Formula2) { continue }
                $wrote += "$at=$($cell.Formula2)$(if ($cell.Font.Bold) { '*' })"
                if (-not $format -and $cell.HasFormula) { $format = $cell.NumberFormat }
            }
            $result = "$($wrote -join ' ; ') | $format"
        }
        $lines += "$name | $cells | $selection | $ask => $($result -replace "Quick$($lines.Count)\b", 'Table1')"
        $lines[-1]
        # The callout goes with the selection.
        [void]$s.Range('J20').Select()
        Start-Sleep -Milliseconds 200
    }
    [IO.File]::WriteAllLines($Out, $lines)
} finally { Stop-OwnExcel $x }
