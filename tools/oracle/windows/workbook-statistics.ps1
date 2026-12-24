# Reads what Excel's Review > Workbook Statistics counts, for every
# visible sheet of each file given, and writes it as the case file
# `workbook-statistics-cases.txt` that `zcel_io`'s test reads:
#
#     file <tab> sheet in front <tab> Label=count ... <tab> Label=count ...
#
# the current sheet's counts first, then the workbook's, in the dialog's
# order. The dialog has no object model: it is opened and read through UI
# Automation, in an Excel of the script's own, which has to be visible.
#
# Usage: workbook-statistics.ps1 [-Out cases.txt] file1.xlsx ...
[CmdletBinding(PositionalBinding = $false)]
param(
    [string] $Out,
    [Parameter(ValueFromRemainingArguments)] [string[]] $Files
)
. "$PSScriptRoot\own-excel.ps1"

$read = {
    param($excelPid)
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $A = [System.Windows.Automation.AutomationElement]
    $T = [System.Windows.Automation.TreeScope]
    $C = [System.Windows.Automation.ControlType]
    function Find-Named($root, $name, $type) {
        $root.FindFirst($T::Descendants, (New-Object System.Windows.Automation.AndCondition(
            (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)),
            (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)))))
    }
    $mine = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int] $excelPid)
    $main = $A::RootElement.FindAll($T::Children, $mine) |
        Where-Object { $_.Current.ClassName -eq 'XLMAIN' } | Select-Object -First 1
    $tab = Find-Named $main 'Review' $C::TabItem
    $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    for ($i = 0; $i -lt 40; $i++) {
        $button = Find-Named $main 'Workbook Statistics' $C::Button
        if ($button) { break }
        Start-Sleep -Milliseconds 100
    }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    for ($i = 0; $i -lt 100; $i++) {
        Start-Sleep -Milliseconds 100
        # The dialog is a window of its own beside Excel's.
        $dialog = $A::RootElement.FindAll($T::Children, $mine) |
            Where-Object { $_.Current.ClassName -eq 'NUIDialog' } | Select-Object -First 1
        $ok = if ($dialog) { Find-Named $dialog 'OK' $C::Button }
        if ($ok) { break }
    }
    $isText = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $C::Text)
    $dialog.FindAll($T::Descendants, $isText) | ForEach-Object { $_.Current.Name }
    $ok.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

$lines = @()
$x = Start-OwnExcel -Seconds 900
try {
    $x.Visible = $true
    foreach ($f in $Files) {
        $f = (Resolve-Path $f).Path
        $b = $x.Workbooks.Open($f, 0, $true)
        foreach ($s in @($b.Sheets)) {
            if ($s.Visible -ne -1) { continue }
            [void] $s.Activate()
            $job = Start-Job -ScriptBlock $read -ArgumentList $OwnExcelPid
            $texts = @(Receive-Job $job -Wait -AutoRemoveJob)
            $at = $texts.IndexOf('Workbook')
            $pairs = {
                param($from, $to)
                $(for ($i = $from; $i + 1 -le $to; $i += 2) { "$($texts[$i])=$($texts[$i + 1])" }) -join ' | '
            }
            $line = @((Split-Path $f -Leaf), $s.Name, (& $pairs 1 ($at - 1)), (& $pairs ($at + 1) ($texts.Count - 1))) -join "`t"
            $line
            $lines += $line
        }
        $b.Close($false)
    }
} finally { Stop-OwnExcel $x }
if ($Out) { [IO.File]::WriteAllText($Out, ($lines -join "`n") + "`n") }
