param(
    [Parameter(Mandatory)][string]$Setup,
    [string]$Screenshots = 'screenshots-installed'
)

$ErrorActionPreference = 'Stop'
$folder = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs\MD Converter'
$exe = Join-Path $folder 'MD Converter.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'MD Converter.lnk'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{E3F2CCE8-AC67-4913-AA9D-36CB5180C814}_is1'

function Invoke-Silent([string]$File) {
    $run = Start-Process $File '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
    if ($run.ExitCode -ne 0) { throw "$File ended with exit code $($run.ExitCode)" }
}

foreach ($attempt in 'install', 'install over the previous version') {
    Invoke-Silent (Resolve-Path $Setup).Path
    foreach ($path in $exe, $shortcut, $registry) {
        if (-not (Test-Path $path)) { throw "${attempt}: missing $path" }
    }
}

& "$PSScriptRoot/check-exe.ps1" -Exe $exe -Screenshots $Screenshots

Invoke-Silent (Join-Path $folder 'unins000.exe')
$deadline = (Get-Date).AddSeconds(30)
while ((Test-Path $folder) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
foreach ($path in $folder, $shortcut, $registry) {
    if (Test-Path $path) { throw "uninstall left $path" }
}
Write-Host 'OK: installed, reinstalled, checked and uninstalled'
