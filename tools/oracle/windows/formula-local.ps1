# How a localised Excel writes formulas: for each case, the invariant
# (en-US) formula is set through Range.Formula and read back through
# Range.FormulaLocal, which Excel writes with its UI language's function
# names, TRUE/FALSE and error values and with Windows' list and decimal
# separators. The cases are every function zcel knows (from
# crates/zcel_core/src/formula/catalog.rs, each called with as few
# arguments as Excel takes) and the separator cases in
# formula-local-cases.txt.
#
#     pwsh tools/oracle/windows/formula-local.ps1 -Out de-DE.tsv
#
# The output is a tab-separated file of `invariant<TAB>local` lines (both
# as Excel writes them back, Formula2 and Formula2Local), with a
# header line saying Excel's UI language and Windows' separators, which
# the ignored test `formula::locale::tests::matches_a_localised_excel`
# compares with zcel:
#
#     $env:ZCEL_FORMULA_LOCAL = "de-DE.tsv"
#     cargo test -p zcel_core --lib matches_a_localised_excel -- --ignored
#
# It needs an Excel whose UI language is the one checked (a language pack,
# File > Options > Language) and Windows' regional format set to the same
# country, so the separators match. It changes neither: a run on an
# English Excel just says so and stops, unless -AllowEnglish is given (for
# trying the script itself).

param(
    [Parameter(Mandatory)] [string] $Out,
    [switch] $AllowEnglish
)

$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..\..')
$catalog = Get-Content -Raw -Encoding utf8 (Join-Path $root 'crates\zcel_core\src\formula\catalog.rs')
$body = ($catalog -split 'const FUNCTIONS: &\[FunctionInfo\] = &\[', 2)[1]
$body = ($body -split '\n\];', 2)[0]
$functions = [regex]::Matches($body, '\bf\(\s*"([^"]+)"') | ForEach-Object { $_.Groups[1].Value }
$extra = Get-Content -Encoding utf8 (Join-Path $PSScriptRoot 'formula-local-cases.txt') |
    Where-Object { $_ -and -not $_.StartsWith('#') }

$excel = New-Object -ComObject Excel.Application
try {
    $excel.DisplayAlerts = $false
    $ui = $excel.LanguageSettings.LanguageID(2)   # msoLanguageIDUI
    $list = $excel.International(5)               # xlListSeparator
    $decimal = $excel.International(3)            # xlDecimalSeparator
    $cols = $excel.International(14)              # xlColumnSeparator
    $rows = $excel.International(15)              # xlRowSeparator
    Write-Host "Excel $($excel.Version) build $($excel.Build), UI language $ui, list separator '$list', decimal '$decimal', array columns '$cols', rows '$rows'"
    if ($ui -eq 1033 -and -not $AllowEnglish) {
        Write-Host 'Excel shows English here, so its formulas are the invariant ones: nothing to compare.'
        exit 2
    }
    $book = $excel.Workbooks.Add()
    $cell = $book.Worksheets.Item(1).Range('A1')
    $lines = [System.Collections.Generic.List[string]]::new()
    $lines.Add("# ui=$ui list=$list decimal=$decimal cols=$cols rows=$rows excel=$($excel.Build)")
    $skipped = @()
    foreach ($name in $functions) {
        $done = $false
        # The fewest arguments Excel takes; the values do not matter, but
        # some must be references.
        $tries = @('') + (1..9 | ForEach-Object { (@('1') * $_) -join ',' }) +
            (1..9 | ForEach-Object { (@('A1:A2') * $_) -join ',' }) +
            (2..9 | ForEach-Object { (@('A1:A2') + @('1') * ($_ - 1)) -join ',' })
        foreach ($a in $tries) {
            $formula = "=$name($a)"
            try {
                $cell.Formula2 = $formula
                $lines.Add("$($cell.Formula2)`t$($cell.Formula2Local)")
                $done = $true
                break
            } catch { }
        }
        if (-not $done) { $skipped += $name }
    }
    foreach ($formula in $extra) {
        try {
            $cell.Formula2 = $formula
            $lines.Add("$($cell.Formula2)`t$($cell.Formula2Local)")
        } catch { $skipped += $formula }
    }
    $book.Close($false)
    [System.IO.File]::WriteAllLines($Out, $lines, [System.Text.UTF8Encoding]::new($false))
    Write-Host "$($lines.Count - 1) formulas written to $Out"
    if ($skipped) { Write-Host "Excel took none of: $($skipped -join ', ')" }
} finally {
    $excel.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($excel)
}
