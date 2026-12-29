param(
    [switch]$SkipTests,
    [switch]$RegisterShortcut
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$version = "v2.0.0"
$distDir = Join-Path $root "dist\PeripheralHub-$version-win-x64"
$zipPath = Join-Path $root "dist\PeripheralHub-$version-win-x64.zip"
$exeSrc = Join-Path $root "target\release\PeripheralHub.exe"

if (-not $SkipTests) {
    Write-Host "Running Rust unit tests (release)..." -ForegroundColor Cyan
    cargo test --workspace --release
    if ($LASTEXITCODE -ne 0) { throw "Tests failed." }
}

$running = Get-Process -Name "PeripheralHub" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Stopping running PeripheralHub instance before replacing dist..." -ForegroundColor Yellow
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 400
}

Write-Host "Building PeripheralHub $version (Rust native Win32 + Direct2D + WinRT)..." -ForegroundColor Cyan
cargo build --release --bin PeripheralHub
if ($LASTEXITCODE -ne 0) { throw "Cargo release build failed." }

if (Test-Path $distDir) { Remove-Item $distDir -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Copy-Item $exeSrc (Join-Path $distDir "PeripheralHub.exe") -Force
Copy-Item (Join-Path $root "README.md") (Join-Path $distDir "README.md") -Force

Compress-Archive -Path "$distDir\*" -DestinationPath $zipPath -CompressionLevel Optimal

$exeBytes = (Get-Item (Join-Path $distDir "PeripheralHub.exe")).Length
$totalBytes = (Get-ChildItem $distDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
$zipBytes = (Get-Item $zipPath).Length

Write-Host ("EXE binary:     {0:N2} MB ({1} bytes)" -f ($exeBytes / 1MB), $exeBytes) -ForegroundColor Green
Write-Host ("Release folder: {0} ({1:N2} MB)" -f $distDir, ($totalBytes / 1MB)) -ForegroundColor Green
Write-Host ("Portable ZIP:   {0} ({1:N2} MB)" -f $zipPath, ($zipBytes / 1MB)) -ForegroundColor Green

if ($RegisterShortcut) {
    $exe = Join-Path $distDir "PeripheralHub.exe"
    $proc = Start-Process -FilePath $exe -ArgumentList "--smoke-test" -PassThru -Wait
    if ($proc.ExitCode -ne 0) { throw "Smoke test failed with exit code $($proc.ExitCode)." }
    Write-Host "Smoke test passed (exit 0)." -ForegroundColor Green
}
