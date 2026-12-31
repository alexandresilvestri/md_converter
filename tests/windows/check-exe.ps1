param([Parameter(Mandatory)][string]$Exe)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot/../..").Path
$fixtures = (Resolve-Path (Join-Path $repo 'rust/bridge/tests/fixtures')).Path
$expected = Join-Path $repo 'rust/bridge/tests/expected'
$work = Join-Path ([IO.Path]::GetTempPath()) "md-converter-$([guid]::NewGuid())"
$out = Join-Path $work 'out'
New-Item -ItemType Directory $out | Out-Null

$env:MDGUI_SELFTEST = $fixtures
$env:MDGUI_SELFTEST_OUT = $out
$log = Join-Path $work 'stdout.txt'
$run = Start-Process (Resolve-Path $Exe) -PassThru -RedirectStandardOutput $log -RedirectStandardError "$work/stderr.txt"
$handle = $run.Handle
if (-not $run.WaitForExit(120000)) {
    $run.Kill()
    throw 'self-test did not finish in 2 minutes'
}
Remove-Item Env:MDGUI_SELFTEST, Env:MDGUI_SELFTEST_OUT

$text = Get-Content -Raw -Encoding utf8 $log
Write-Host $text
Get-Content -Raw -Encoding utf8 "$work/stderr.txt" | Write-Host
if ($run.ExitCode -ne 1) { throw "expected exit code 1, got $($run.ExitCode)" }
if ($text -notmatch 'selftest: 11/12 succeeded') { throw 'expected 11/12 conversions' }

$failed = @()
$files = Get-ChildItem $expected -Filter *.md
if ($files.Count -ne 11) { throw "expected 11 reference files, found $($files.Count)" }
foreach ($file in $files) {
    $source = $file.BaseName
    $actual = Join-Path $out ([IO.Path]::ChangeExtension($source, '.md'))
    $want = [IO.File]::ReadAllText($file.FullName)
    $got = [IO.File]::ReadAllText($actual).Replace((Join-Path $fixtures $source), "tests/fixtures/$source")
    if ($got -cne $want) { $failed += $source }
}
if ($failed) { throw "output differs from the reference: $($failed -join ', ')" }
Write-Host "OK: 11 files match the reference on $([Environment]::OSVersion.VersionString)"
