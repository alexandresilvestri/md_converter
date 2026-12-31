param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Screenshots = 'screenshots'
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot/../..").Path
$fixtures = (Resolve-Path (Join-Path $repo 'rust/bridge/tests/fixtures')).Path
$expected = (Resolve-Path (Join-Path $repo 'rust/bridge/tests/expected')).Path
$exePath = (Resolve-Path $Exe).Path
$work = Join-Path ([IO.Path]::GetTempPath()) "md-converter-$([guid]::NewGuid())"
$shots = (New-Item -ItemType Directory -Force $Screenshots).FullName
New-Item -ItemType Directory $work | Out-Null

function Invoke-App([string]$Name, [hashtable]$Variables, [int]$ExitCode) {
    $log = Join-Path $work "$Name.out.txt"
    $errors = Join-Path $work "$Name.err.txt"
    $Variables['APPDATA'] = Join-Path $work 'appdata'
    $previous = @{}
    foreach ($key in $Variables.Keys) {
        $previous[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $Variables[$key])
    }
    try {
        $run = Start-Process $exePath -PassThru -RedirectStandardOutput $log -RedirectStandardError $errors
        $null = $run.Handle
        if (-not $run.WaitForExit(120000)) {
            $run.Kill()
            throw "${Name}: did not finish in 2 minutes"
        }
    } finally {
        foreach ($key in $previous.Keys) {
            if ($null -eq $previous[$key]) { Remove-Item "Env:$key" } else { Set-Item "Env:$key" $previous[$key] }
        }
    }
    $text = [IO.File]::ReadAllText($log)
    Write-Host "--- $Name (exit code $($run.ExitCode))`n$text`n$([IO.File]::ReadAllText($errors))"
    if ($run.ExitCode -ne $ExitCode) { throw "${Name}: expected exit code $ExitCode, got $($run.ExitCode)" }
    $text
}

function Assert-Reference([string]$Out, [string]$Source) {
    $files = Get-ChildItem $expected -Filter *.md
    if ($files.Count -ne 11) { throw "expected 11 reference files, found $($files.Count)" }
    $failed = foreach ($file in $files) {
        $name = $file.BaseName
        $actual = Join-Path $Out ([IO.Path]::ChangeExtension($name, '.md'))
        $got = [IO.File]::ReadAllText($actual).Replace((Join-Path $Source $name), "tests/fixtures/$name")
        if ($got -cne [IO.File]::ReadAllText($file.FullName)) { $name }
    }
    if ($failed) { throw "output differs from the reference: $($failed -join ', ')" }
}

$info = (Get-Item $exePath).VersionInfo
if ($info.ProductName -ne 'MD Converter' -or $info.ProductVersion -notlike '0.*') {
    throw "unexpected version info: $($info.ProductName) $($info.ProductVersion)"
}
Add-Type -AssemblyName System.Drawing
[Drawing.Icon]::ExtractAssociatedIcon($exePath).ToBitmap().Save((Join-Path $shots 'icon.png'))

$out = Join-Path $work 'out'
$text = Invoke-App 'self-test' @{ MDGUI_SELFTEST = $fixtures; MDGUI_SELFTEST_OUT = $out } 1
if ($text -notmatch 'selftest: 11/12 succeeded') { throw 'expected 11/12 conversions' }
Assert-Reference $out $fixtures

$inputs = Join-Path $work 'inputs'
Copy-Item -Recurse $fixtures $inputs
$converted = Join-Path $shots 'converted.png'
$text = Invoke-App 'window' @{ MDGUI_UITEST = $inputs; MDGUI_SHOT = $converted } 0
if (([regex]::Matches($text, '"status":"concluído"')).Count -ne 11) { throw 'expected 11 converted rows' }
Assert-Reference $inputs $inputs

foreach ($theme in 'light', 'dark') {
    $shot = Join-Path $shots "statuses-$theme.png"
    $null = Invoke-App "statuses-$theme" @{ MDGUI_DEMO = '1'; MDGUI_THEME = $theme; MDGUI_SHOT = $shot } 0
}
foreach ($scale in '1.5', '2') {
    $shot = Join-Path $shots "statuses-scale-$scale.png"
    $null = Invoke-App "statuses-scale-$scale" @{ MDGUI_DEMO = '1'; SLINT_SCALE_FACTOR = $scale; MDGUI_SHOT = $shot } 0
}
foreach ($shot in 'converted', 'statuses-light', 'statuses-dark', 'statuses-scale-1.5', 'statuses-scale-2') {
    if (-not (Test-Path (Join-Path $shots "$shot.png"))) { throw "missing screenshot: $shot" }
}
Write-Host "OK on $([Environment]::OSVersion.VersionString)"
