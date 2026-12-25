# Makes linked-objects.xlsx of fixtures/metafiles: the package that
# add-linked-objects.py writes from embedded.xlsx, opened and saved by
# Excel, which updates no link. Run scrub.py on it before committing it.
param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$fixtures = Resolve-Path "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\metafiles"
python -I -X utf8 "$PSScriptRoot\add-linked-objects.py" "$fixtures\embedded.xlsx" "$Folder\by-hand.xlsx"
if ($LASTEXITCODE) { throw 'add-linked-objects.py failed' }
$x = Start-OwnExcel -Seconds 100
$x.AskToUpdateLinks = $false
try {
    $w = $x.Workbooks.Open("$Folder\by-hand.xlsx", 0)
    $w.RemovePersonalInformation = $true
    $w.SaveAs("$Folder\linked-objects.xlsx", 51)
    foreach ($shape in $w.Worksheets.Item(1).Shapes) { "$($shape.Name): type $($shape.Type)" }
    $w.Close($false)
}
finally { Stop-OwnExcel $x }
