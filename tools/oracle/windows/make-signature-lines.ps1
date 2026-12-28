# Has Excel for Windows make the workbook zcel's signature lines are tested
# on, signature-lines.xlsx: on its first sheet one with everything set up,
# one as Excel makes it and one hidden, given a name and not locked,
# beside a note, which is in the same drawing. Nothing is signed, and no
# certificate is looked for.
#
#   pwsh tools/oracle/windows/make-signature-lines.ps1 [-Out dir]
#   pwsh tools/oracle/windows/make-signature-lines.ps1 -Check file.xlsx
#
# With -Check, writes what Excel reads of each line of a workbook, one
# value to a line; the workbook is opened to be read and closed again.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Office = '{00000000-0000-0000-0000-000000000000}'

function Show-Lines($wb) {
    # msoSignatureSubsetSignatureLines: without it only signed ones.
    $lines = $wb.Signatures; $lines.Subset = 2
    foreach ($line in $lines) {
        $u = $line.Setup
        "signer=$($u.SuggestedSigner)"
        "title=$($u.SuggestedSignerLine2)"
        "email=$($u.SuggestedSignerEmail)"
        "instructions=$($u.SigningInstructions -replace "`r?`n", '\n')"
        "comments=$($u.AllowComments) date=$($u.ShowSignDate) signed=$($line.IsSigned) setup=$($line.CanSetup)"
    }
    foreach ($s in $wb.Worksheets) {
        foreach ($h in $s.Shapes) {
            if ($h.Type -ne 13) { continue }
            '{0}!{1}: at {2:0.##}, {3:0.##}, {4:0.##} by {5:0.##}, placement {6}, visible {7}, locked {8}, alt {9}' -f `
                $s.Name, $h.Name, $h.Left, $h.Top, $h.Width, $h.Height, $h.Placement, $h.Visible, $h.Locked, $h.AlternativeText
        }
    }
}

$x = Start-OwnExcel -Seconds 180
try {
    if ($Check) {
        $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        Show-Lines $wb
        $wb.Close($false)
        return
    }
    $wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
    $s = $wb.Sheets(1); $s.Name = 'Contract'
    $s.Range('A1').Value2 = 'Contract'
    [void] $s.Range('A2').AddComment('A note')
    [void] $s.Range('D8').Select()
    $u = $wb.Signatures.AddSignatureLine($Office).Setup
    $u.SuggestedSigner = 'Ada Example'
    $u.SuggestedSignerLine2 = 'Head of "Tests" & <more>'
    $u.SuggestedSignerEmail = 'ada@example.com'
    $u.SigningInstructions = "Read it first.`r`nThen sign."
    $u.AllowComments = $true
    $u.ShowSignDate = $false
    [void] $s.Range('D20').Select()
    [void] $wb.Signatures.AddSignatureLine($Office)
    [void] $s.Range('I8').Select()
    $wb.Signatures.AddSignatureLine($Office).Setup.SuggestedSigner = 'Nobody'
    $last = $s.Shapes($s.Shapes.Count)
    $last.Name = 'My line'; $last.Visible = 0; $last.Locked = $false
    [void] $s.Range('A1').Select()
    [void] $wb.Sheets.Add([Type]::Missing, $s)
    $s.Activate()
    $wb.SaveAs([IO.Path]::GetFullPath("$Out\signature-lines.xlsx"), 51)
    Show-Lines $wb
    $wb.Close($false)
} finally {
    Stop-OwnExcel $x
}
