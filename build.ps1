$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
if (-not $cargo) {
    $cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
}
# Do not embed the build machine's user profile or workspace path in the binary.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=C:\build --remap-path-prefix=$root=C:\src"
& $cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$dist = Join-Path $root 'dist\CrosshairLite'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item (Join-Path $root 'target\release\crosshair-lite.exe') (Join-Path $dist 'CrosshairLite.exe') -Force
Copy-Item (Join-Path $root 'assets\crosshair.ico') (Join-Path $dist 'crosshair.ico') -Force
Copy-Item (Join-Path $root 'assets\sample-crosshair.png') (Join-Path $dist 'sample-crosshair.png') -Force
Copy-Item (Join-Path $root 'README.md') (Join-Path $dist 'README.md') -Force
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $dist 'LICENSE.txt') -Force

$shots = Join-Path $dist 'Screenshots'
New-Item -ItemType Directory -Force -Path $shots | Out-Null
foreach ($name in 'settings_window.png', 'png_loaded_window.png') {
    $source = Join-Path $root "screenshots\$name"
    if (Test-Path $source) { Copy-Item $source (Join-Path $shots $name) -Force }
}

$zip = Join-Path $root 'dist\CrosshairLite-1.0.0-win64.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $dist -DestinationPath $zip
Write-Host "Built $zip"

