param(
    [switch]$SkipTests,
    [switch]$RegisterShortcut
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$sln = Join-Path $root "PeripheralHub.sln"
$appProj = Join-Path $root "src\PeripheralHub.App\PeripheralHub.App.csproj"
$distDir = Join-Path $root "dist\PeripheralHub-v1.0.1-win-x64"
$zipPath = Join-Path $root "dist\PeripheralHub-v1.0.1-win-x64.zip"

if (-not $SkipTests) {
    Write-Host "Running unit tests..." -ForegroundColor Cyan
    dotnet test $sln -c Release --nologo
    if ($LASTEXITCODE -ne 0) { throw "Tests failed." }
}

$running = Get-Process -Name "PeripheralHub" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Stopping running PeripheralHub instance before replacing dist..." -ForegroundColor Yellow
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 400
}

if (Test-Path $distDir) { Remove-Item $distDir -Recurse -Force }
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Write-Host "Publishing PeripheralHub v1.0.1 (win-x64 framework-dependent, trimmed native libs)..." -ForegroundColor Cyan
dotnet publish $appProj `
    -c Release `
    -r win-x64 `
    --self-contained false `
    -p:PublishSingleFile=false `
    -p:DebugType=none `
    -p:DebugSymbols=false `
    -o $distDir

if ($LASTEXITCODE -ne 0) { throw "Publish failed." }

Copy-Item (Join-Path $root "README.md") (Join-Path $distDir "README.md") -Force

Compress-Archive -Path "$distDir\*" -DestinationPath $zipPath -CompressionLevel Optimal

$totalBytes = (Get-ChildItem $distDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
$zipBytes = (Get-Item $zipPath).Length

Write-Host ("Release folder: {0} ({1:N2} MB)" -f $distDir, ($totalBytes / 1MB)) -ForegroundColor Green
Write-Host ("Portable ZIP:   {0} ({1:N2} MB)" -f $zipPath, ($zipBytes / 1MB)) -ForegroundColor Green

if ($RegisterShortcut) {
    $exe = Join-Path $distDir "PeripheralHub.exe"
    Start-Process -FilePath $exe -ArgumentList "--smoke-test" -Wait
}
