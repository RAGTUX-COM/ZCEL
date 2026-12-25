# Makes splits.xls and splits.xlsx in the folder given: a sheet for each
# pane of a window split both ways and split one way, that pane active and
# every pane with a selection of its own. Prints the cell Excel has active
# on each sheet when it opens the files. Run scrub.py on the files before
# committing them.
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 180
try {
    $w = $x.Workbooks.Add()
    $w.RemovePersonalInformation = $true
    $cells = 'A1', 'D2', 'B9', 'E12'
    # The columns and rows before the split, and the pane left active.
    $splits = (2, 5, 1), (2, 5, 2), (2, 5, 3), (2, 5, 4), (0, 5, 1), (0, 5, 2), (2, 0, 1), (2, 0, 2)
    for ($i = 0; $i -lt $splits.Count; $i++) {
        $columns, $rows, $active = $splits[$i]
        if ($i -gt 0) { [void]$w.Worksheets.Add([Type]::Missing, $w.Worksheets.Item($i)) }
        $sheet = $w.Worksheets.Item($i + 1)
        $sheet.Name = "Split $columns $rows, pane $active"
        [void]$sheet.Activate()
        $window = $x.ActiveWindow
        $window.SplitColumn = $columns
        $window.SplitRow = $rows
        for ($p = 1; $p -le $window.Panes.Count; $p++) {
            [void]$window.Panes.Item($p).Activate()
            [void]$sheet.Range($cells[$p - 1]).Select()
        }
        [void]$window.Panes.Item($active).Activate()
    }
    $w.SaveAs("$Folder\splits.xls", 56)
    $w.SaveAs("$Folder\splits.xlsx", 51)
    $w.Close($false)
    foreach ($kind in 'xls', 'xlsx') {
        $w = $x.Workbooks.Open("$Folder\splits.$kind", 0, $true)
        foreach ($sheet in $w.Worksheets) {
            [void]$sheet.Activate()
            "${kind} $($sheet.Name): $($x.ActiveCell.Address($false, $false))"
        }
        $w.Close($false)
    }
}
finally { Stop-OwnExcel $x }
