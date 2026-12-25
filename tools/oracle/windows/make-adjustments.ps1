# Has Excel for Windows make the workbook zcel's Corrections, saturation,
# tone and artistic effects are tested on, picture-adjustments.xlsx: one
# image of ours, "plain" as it is, and again with each of what is listed
# below. Excel writes the image that comes out beside the one that was,
# without loss, so the file says what Excel makes of every dot.
#
#   pwsh tools/oracle/windows/make-adjustments.ps1 [-Out dir]
#
# A picture's name says what was done to it: "light 0.2 -0.4 + sharpen 0.5",
# in the order it was. Excel stays hidden; nothing goes through the
# clipboard. Effect 28 is not to be asked for: Excel falls over.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
# Not the folder of make-pictures.ps1: with that there, the test of a link
# whose file is missing fails.
$Files = Join-Path ([IO.Path]::GetTempPath()) "zcel-adjustments-$PID"
New-Item -ItemType Directory -Force $Files | Out-Null
python "$PSScriptRoot\picture-files.py" $Files

# MsoPictureEffectType.
$Kinds = @{ light = 3; sharpen = 25; saturation = 24; temperature = 7; blur = 2; cutout = 8; pencil = 20 }
$Asked = @(
    'light 0.4 0', 'light -0.4 0', 'light 0 0.4', 'light 0 -0.4', 'light 0.2 -0.2', 'light -0.2 0.2', 'light 0.75 0.8'
    'sharpen 0.5', 'sharpen 1', 'sharpen -0.5', 'sharpen -1'
    'saturation 0', 'saturation 0.33', 'saturation 2', 'saturation 4'
    'temperature 4700', 'temperature 5900', 'temperature 8800', 'temperature 11200'
    'sharpen 0.25 + temperature 5300 + saturation 0.66 + light 0.2 0.2'
    'light 0.2 0.2 + saturation 2'
    'blur 10', 'blur 4', 'cutout 2', 'pencil 27 + light 0.2 0'
)
$x = Start-OwnExcel -Seconds 600
try {
    $wb = $x.Workbooks.Add(); $wb.RemovePersonalInformation = $true
    $s = $wb.Sheets(1); $n = 0
    foreach ($name in @('plain', 'plain jpg') + $Asked + @('jpg light 0.2 0')) {
        $file = if ($name -like '*jpg*') { 'scene.jpg' } else { 'scene.png' }
        $p = $s.Shapes.AddPicture("$Files\$file", 0, -1, 20 + 130 * ($n % 6), 20 + 100 * [math]::Floor($n / 6), -1, -1); $n++
        $p.Name = $name
        if ($name -like 'plain*') { continue }
        foreach ($one in ($name -replace '^jpg ', '') -split ' \+ ') {
            $kind, $values = $one -split ' '
            $effect = $p.Fill.PictureEffects.Insert($Kinds[$kind]); $k = 1
            # Of an artistic effect the first value is how much shows
            # through it; blur has none.
            if ($kind -in 'cutout', 'pencil') { $k = 2 }
            foreach ($v in $values) {
                $effect.EffectParameters.Item($k).Value = [single]::Parse($v, [cultureinfo]::InvariantCulture); $k++
            }
        }
    }
    $wb.SaveAs("$Out\picture-adjustments.xlsx", 51); $wb.Close($false)
    'picture-adjustments.xlsx'
} finally {
    Stop-OwnExcel $x
    Remove-Item -LiteralPath $Files -Recurse -Force
}
