# The open check, end to end: saves files through zcel and has Excel for
# Windows open every one, failing on a repair or an open error. Run by
# .forgejo/workflows/excel-oracle.yml on the w11 runner, and by hand:
#
#   pwsh tools/oracle/windows/resave-check.ps1 [-Out dir] [-Timeout 60]
#
# Into $Out it writes
#   resaved/corpus/        each corpus file loaded and saved by zcel, unedited
#   resaved/excel-oracle/  the same for the files Excel made
#   zcel/                  the files write_files_for_excel makes (charts,
#                          threads, header pictures, pivots edited by zcel),
#                          and the app's write_table_files_for_excel (tables
#                          given header, totals and new rows by the grid),
#                          write_insert_cells_files_for_excel (Insert and
#                          Delete Cells) and write_rich_edit_files_for_excel
#                          (characters formatted in the cell editor)
#   canary/broken.xlsx     a file with a truncated sheet, which must fail
#   failed/                a copy of every file that did not open cleanly
#   summary.txt            open-check's verdict on each file
# and exits 1 if any zcel file fails or the canary opens.
param(
    [string] $Out = "$env:TEMP\zcel-oracle",
    [int] $Timeout = 60
)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..")
$fixtures = "$root\crates\zcel_io\tests\fixtures"
$Out = [IO.Path]::GetFullPath($Out)
# All but the ledger of own-excel.ps1, whose folder this may be.
if (Test-Path $Out) { Get-ChildItem -Force $Out | Where-Object Name -NE 'ledger.txt' | Remove-Item -Recurse -Force }
New-Item -ItemType Directory -Force $Out | Out-Null
$summary = "$Out\summary.txt"

Push-Location $root
try {
    # ---- Files written by zcel --------------------------------------------
    cargo build --locked -q -p zcel_io --example resave
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $resave = "$target\debug\examples\resave.exe"
    foreach ($set in 'corpus', 'excel-oracle') {
        $dir = New-Item -ItemType Directory -Force "$Out\resaved\$set"
        foreach ($f in Get-ChildItem "$fixtures\$set\*" -Include *.xlsx, *.xlsm) {
            & $resave $f.FullName "$dir\$($f.Name)"
            if ($LASTEXITCODE) { throw "zcel could not resave $($f.Name)" }
        }
    }
    $env:ZCEL_ORACLE_DIR = $Out
    cargo test --locked -q -p zcel_io --test excel_oracle -- --ignored write_files_for_excel
    if ($LASTEXITCODE) { throw 'write_files_for_excel failed' }
    cargo test --locked -q -p zcel_io --test structure -- --ignored write_files_for_excel
    if ($LASTEXITCODE) { throw 'write_files_for_excel (structure) failed' }
    cargo test --locked -q -p zcel --bin zcel -- --ignored write_table_files_for_excel
    if ($LASTEXITCODE) { throw 'write_table_files_for_excel failed' }
    cargo test --locked -q -p zcel --bin zcel -- --ignored write_insert_cells_files_for_excel
    if ($LASTEXITCODE) { throw 'write_insert_cells_files_for_excel failed' }
    cargo test --locked -q -p zcel --bin zcel -- --ignored write_rich_edit_files_for_excel
    if ($LASTEXITCODE) { throw 'write_rich_edit_files_for_excel failed' }

    # ---- The canary: a sheet cut off mid-way, which Excel must refuse -----
    # Without it, a check that stopped seeing repairs would pass everything.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    New-Item -ItemType Directory -Force "$Out\canary" | Out-Null
    $canary = "$Out\canary\broken.xlsx"
    Copy-Item "$Out\resaved\corpus\values.xlsx" $canary
    $zip = [IO.Compression.ZipFile]::Open($canary, 'Update')
    try {
        $entry = $zip.GetEntry('xl/worksheets/sheet1.xml')
        $r = New-Object IO.StreamReader($entry.Open()); $xml = $r.ReadToEnd(); $r.Close()
        $entry.Delete()
        $w = New-Object IO.StreamWriter($zip.CreateEntry('xl/worksheets/sheet1.xml').Open())
        $w.Write($xml.Substring(0, [int]($xml.Length / 2))); $w.Close()
    } finally { $zip.Dispose() }
} finally { Pop-Location }

# ---- Excel opens each one --------------------------------------------------
$groups = [ordered]@{
    'resaved/corpus'       = "$Out\resaved\corpus"
    'resaved/excel-oracle' = "$Out\resaved\excel-oracle"
    'zcel'                 = "$Out\zcel"
}
$failures = 0
foreach ($name in $groups.Keys) {
    $files = @(Get-ChildItem "$($groups[$name])\*" -Include *.xlsx, *.xlsm | ForEach-Object FullName)
    "== $name ($($files.Count) files)" | Tee-Object -Append $summary
    & "$PSScriptRoot\open-check.ps1" -Timeout $Timeout -Failed "$Out\failed\$name" @files |
        Tee-Object -Append $summary
    if ($LASTEXITCODE) { $failures++ }
}
"== canary (must not open)" | Tee-Object -Append $summary
& "$PSScriptRoot\open-check.ps1" -Timeout $Timeout $canary | Tee-Object -Append $summary
$canaryOpened = -not $LASTEXITCODE
if ($canaryOpened) {
    "The canary opened cleanly: the check cannot see repairs." | Tee-Object -Append $summary
}

if ($failures -or $canaryOpened) {
    "FAILED: see $summary and $Out\failed" | Tee-Object -Append $summary
    exit 1
}
"PASSED: Excel opened every file zcel wrote without repair" | Tee-Object -Append $summary
