# Builds the Windows app and its installers into dist\windows.
# The installers need the Tauri CLI: cargo install tauri-cli --version "^2" --locked
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot
$DistDir = Join-Path $RepoRoot "dist\windows"

# PowerShell does not stop when a program fails, so check every one.
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with code $LASTEXITCODE" }
}

if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
    Write-Warning "ffmpeg.exe is not on PATH. The app needs it to run: winget install Gyan.FFmpeg"
}
if (Test-Path $DistDir) { Remove-Item -Recurse -Force $DistDir }
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) {
    Write-Host "==> Building the app and its installers..."
    Remove-Item -Recurse -Force "target\release\bundle" -ErrorAction SilentlyContinue
    Invoke-Checked cargo @("tauri", "build", "--bundles", "nsis,msi", "--", "--locked")
    foreach ($Installer in @(
        @{ Pattern = "target\release\bundle\nsis\*-setup.exe"; Name = "LivePhoto-Studio-windows-x64-setup.exe" },
        @{ Pattern = "target\release\bundle\msi\*.msi"; Name = "LivePhoto-Studio-windows-x64.msi" }
    )) {
        $Built = @(Get-ChildItem $Installer.Pattern)
        if ($Built.Count -ne 1) { throw "Expected one file at $($Installer.Pattern), found $($Built.Count)" }
        Copy-Item $Built[0].FullName (Join-Path $DistDir $Installer.Name)
    }
} else {
    Write-Host "==> Tauri CLI not found, building the app without installers..."
    Invoke-Checked cargo @("build", "--locked", "--release", "-p", "livephoto-studio")
    Copy-Item "target\release\livephoto-studio.exe" (Join-Path $DistDir "LivePhoto Studio.exe")
}

Get-ChildItem $DistDir | Format-Table Name, Length
