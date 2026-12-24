$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

Write-Host "==> [1/3] Checking Rust and FFmpeg on Windows..."
cargo --version
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    Write-Warning "ffmpeg.exe not found on PATH. Install via: winget install Gyan.FFmpeg"
}

Write-Host "==> [2/3] Building release binary (livephoto-studio)..."
cargo build --release -p livephoto-studio

$DistDir = Join-Path $RepoRoot "dist\windows"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
Copy-Item -Force (Join-Path $RepoRoot "target\release\livephoto-studio.exe") (Join-Path $DistDir "LivePhoto Studio.exe")

Write-Host "==> [3/3] Checking for Tauri CLI to build .exe/.msi installer..."
if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) {
    cargo tauri build --bundles nsis,msi
} else {
    Write-Host "Portable executable ready at: $DistDir\LivePhoto Studio.exe"
    Write-Host "To build NSIS/MSI installers, install tauri-cli: cargo install tauri-cli --version ^2"
}
