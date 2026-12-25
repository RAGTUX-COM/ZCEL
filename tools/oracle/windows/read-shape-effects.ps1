# Opens in Excel the shapes zcel gave effects and coloured text
# (`write_effects_for_excel` in crates/zcel_io/tests/made_shapes.rs) and
# says what Excel reads of each: its shadow, glow, soft edges, reflection
# and the colour of its text.
#
#   pwsh tools/oracle/windows/read-shape-effects.ps1 file.xlsx [file.xlsx ...]
#
# Excel stays hidden with its alerts off, where it refuses a file it would
# repair rather than ask: such a file is reported as REFUSED and the script
# exits 1. PowerShell 7 and a desktop Excel.
param([Parameter(Mandatory, ValueFromRemainingArguments)] [string[]] $Files)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"
$inv = [Globalization.CultureInfo]::InvariantCulture
function Num($v) { ([double] $v).ToString('0.##', $inv) }

function Told($shape) {
    $out = @()
    $s = $shape.Shadow
    if ($s.Visible) {
        $out += "shadow style=$($s.Style) blur=$(Num $s.Blur) x=$(Num $s.OffsetX) y=$(Num $s.OffsetY) size=$(Num $s.Size) clear=$(Num $s.Transparency)"
    }
    if ($shape.Glow.Radius -gt 0) {
        $c = $shape.Glow.Color
        $out += "glow radius=$(Num $shape.Glow.Radius) theme=$($c.ObjectThemeColor) clear=$(Num $shape.Glow.Transparency)"
    }
    if ($shape.SoftEdge.Radius -gt 0) { $out += "soft radius=$(Num $shape.SoftEdge.Radius) type=$($shape.SoftEdge.Type)" }
    $r = $shape.Reflection
    if ($r.Type -ne 0) { $out += "reflection type=$($r.Type) size=$(Num $r.Size) blur=$(Num $r.Blur) offset=$(Num $r.Offset) clear=$(Num $r.Transparency)" }
    if ($shape.Connector -eq 0 -and $shape.TextFrame2.HasText) {
        $f = $shape.TextFrame2.TextRange.Font.Fill
        $out += "text '$($shape.TextFrame2.TextRange.Text)' rgb=$('{0:X6}' -f $f.ForeColor.RGB) theme=$($f.ForeColor.ObjectThemeColor)"
    }
    if (-not $out) { $out = @('nothing') }
    $out -join '; '
}

$x = Start-OwnExcel -Seconds 300
$bad = 0
try {
    foreach ($file in $Files) {
        $file = (Resolve-Path $file).Path
        "== $(Split-Path $file -Leaf)"
        try { $wb = $x.Workbooks.Open($file, 0, $true) }
        catch { $bad++; "REFUSED: $($_.Exception.Message)"; continue }
        try {
            foreach ($shape in $wb.Worksheets.Item(1).Shapes) { "$($shape.Name): $(Told $shape)" }
        } finally { $wb.Close($false) }
    }
} finally { Stop-OwnExcel $x }
if ($bad) { exit 1 }
