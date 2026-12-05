# Builds target/unicou-proctor-<version>.msi. Needs the WiX v4 CLI: dotnet tool install --global wix
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
cargo build --release -p unicou-proctor
$version = (cargo pkgid -p unicou-proctor) -replace '.*[#@]', ''
$exe = (Resolve-Path 'target/release/unicou-proctor.exe').Path
wix build installer/unicou-proctor.wxs -d "Version=$version" -d "ExePath=$exe" -o "target/unicou-proctor-$version.msi"
Write-Host "built target/unicou-proctor-$version.msi"
