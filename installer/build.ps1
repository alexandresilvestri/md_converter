$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path "$PSScriptRoot/..").Path
Push-Location (Join-Path $repo 'rust')
try {
    cargo build --release --locked -p md-converter
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    $version = ((cargo pkgid -p md-converter) -split '[@#]')[-1]
} finally {
    Pop-Location
}
$dist = (New-Item -ItemType Directory -Force (Join-Path $repo 'dist')).FullName
Copy-Item (Join-Path $repo 'rust/target/release/md-converter.exe') (Join-Path $dist "MD-Converter-$version.exe")
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" "/DAppVersion=$version" (Join-Path $PSScriptRoot 'md-converter.iss')
if ($LASTEXITCODE) { throw 'Inno Setup failed' }
Get-ChildItem $dist | Format-Table Name, Length
