# Opens each file in its own hidden Excel with alerts on, and reports
# whether Excel raised a dialog (a repair prompt) instead of opening it.
# Usage: open-check.ps1 file1.xlsx file2.xlsx ...
param([Parameter(ValueFromRemainingArguments)] [string[]] $Files)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]

function Dialogs($excelPid) {
    $cond = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int]$excelPid)
    $A::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $cond) |
        Where-Object { $_.Current.ClassName -in '#32770', 'NUIDialog' }
}

foreach ($f in $Files) {
    $f = (Resolve-Path $f).Path
    $before = @((Get-Process EXCEL -ErrorAction SilentlyContinue).Id)
    $job = Start-Job -ArgumentList $f -ScriptBlock {
        param($f)
        $x = New-Object -ComObject Excel.Application
        $x.DisplayAlerts = $true
        try {
            $wb = $x.Workbooks.Open($f, 0, $true)
            "OPENED " + $wb.Name
            $wb.Close($false)
        } catch { "ERROR " + $_.Exception.Message }
        $x.Quit()
    }
    $verdict = $null; $texts = @()
    for ($i = 0; $i -lt 60 -and -not $verdict; $i++) {
        Start-Sleep -Milliseconds 500
        if ($job.State -eq 'Completed') { break }
        $new = @((Get-Process EXCEL -ErrorAction SilentlyContinue).Id | Where-Object { $_ -notin $before })
        foreach ($p in $new) {
            foreach ($d in (Dialogs $p)) {
                $texts = $d.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                    [System.Windows.Automation.Condition]::TrueCondition) |
                    ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
                $verdict = 'DIALOG'
                # Answer No (do not repair) or close, so Excel can quit.
                $buttons = $d.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                    (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty,
                        [System.Windows.Automation.ControlType]::Button)))
                $no = $buttons | Where-Object { $_.Current.Name -in 'No', 'OK', 'Close' } | Select-Object -First 1
                if ($no) { $no.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
            }
        }
    }
    $out = Receive-Job $job -Wait -AutoRemoveJob -ErrorAction SilentlyContinue 2>$null
    # Any Excel this file left behind.
    Get-Process EXCEL -ErrorAction SilentlyContinue | Where-Object { $_.Id -notin $before } | Stop-Process -Force -ErrorAction SilentlyContinue
    if (-not $verdict) { $verdict = if ("$out" -like 'OPENED*') { 'CLEAN' } else { 'FAILED' } }
    "{0,-7} {1}" -f $verdict, (Split-Path $f -Leaf)
    if ($texts) { "        " + (($texts | Select-Object -First 8) -join ' | ') }
    if ($verdict -eq 'FAILED') { "        $out" }
}
