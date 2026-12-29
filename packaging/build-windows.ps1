# Builds the Windows app and its installers into dist\windows with FFmpeg bundled.
# The installers need the Tauri CLI: cargo install tauri-cli --version "^2" --locked
# -FfmpegOnly fetches FFmpeg and stops, for the tests.
param([switch]$FfmpegOnly)
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot
$DistDir = Join-Path $RepoRoot "dist\windows"
$BinariesDir = Join-Path $RepoRoot "src-tauri\binaries"
$FfmpegExe = Join-Path $BinariesDir "ffmpeg.exe"
$FfprobeExe = Join-Path $BinariesDir "ffprobe.exe"
$FfmpegLicense = Join-Path $BinariesDir "FFMPEG-LICENSE.txt"

# Pinned official FFmpeg 9.1 Windows x64 essentials release (Gyan) + verified SHA-256.
$FfmpegUrl = "https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip"
$FfmpegSha256 = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd"

# PowerShell does not stop when a program fails, so check every one.
function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed with code $LASTEXITCODE" }
}

function Ensure-BundledFfmpeg {
    if ((Test-Path $FfmpegExe) -and (Test-Path $FfprobeExe) -and (Test-Path $FfmpegLicense)) {
        Write-Host "==> Reusing cached bundled FFmpeg binaries in src-tauri\binaries..."
        return
    }

    Write-Host "==> Downloading pinned FFmpeg 9.1 essentials build for bundling..."
    New-Item -ItemType Directory -Force -Path $BinariesDir | Out-Null
    $TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("lp-ffmpeg-" + [System.Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
    try {
        $ZipPath = Join-Path $TmpDir "ffmpeg.zip"
        $ExtractDir = Join-Path $TmpDir "extract"
        # Use curl.exe when available for reliable retries/speed, fallback to Invoke-WebRequest.
        if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
            Invoke-Checked curl.exe @("-fSL", "--retry", "3", "--retry-delay", "3", "-o", $ZipPath, $FfmpegUrl)
        } else {
            Invoke-WebRequest -Uri $FfmpegUrl -OutFile $ZipPath -UseBasicParsing
        }

        $ActualHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($ActualHash -ne $FfmpegSha256) {
            throw "FFmpeg archive SHA-256 mismatch: expected $FfmpegSha256, got $ActualHash"
        }
        Write-Host "==> Verified FFmpeg SHA-256 ($ActualHash)"

        Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force
        $FoundFfmpeg = Get-ChildItem -Path $ExtractDir -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
        $FoundFfprobe = Get-ChildItem -Path $ExtractDir -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
        $FoundLicense = Get-ChildItem -Path $ExtractDir -Recurse -Filter "LICENSE" | Select-Object -First 1
        if (-not $FoundFfmpeg -or -not $FoundFfprobe) {
            throw "Could not find ffmpeg.exe and ffprobe.exe inside downloaded archive"
        }

        Copy-Item $FoundFfmpeg.FullName $FfmpegExe -Force
        Copy-Item $FoundFfprobe.FullName $FfprobeExe -Force
        if ($FoundLicense) {
            Copy-Item $FoundLicense.FullName $FfmpegLicense -Force
        } else {
            Set-Content -Path $FfmpegLicense -Value "FFmpeg 9.1 (GPLv3) - https://ffmpeg.org/ - https://www.gyan.dev/ffmpeg/builds/"
        }
    } finally {
        Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
    }

    foreach ($Required in @($FfmpegExe, $FfprobeExe, $FfmpegLicense)) {
        if (-not (Test-Path $Required) -or (Get-Item $Required).Length -eq 0) {
            throw "Missing or empty bundled resource: $Required"
        }
    }
    Write-Host "==> Bundled FFmpeg ready in $BinariesDir"
}

Ensure-BundledFfmpeg
if ($FfmpegOnly) { exit 0 }
if (Test-Path $DistDir) { Remove-Item -Recurse -Force $DistDir }
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) {
    Write-Host "==> Building the app and its installers (with bundled FFmpeg)..."
    Remove-Item -Recurse -Force "target\release\bundle" -ErrorAction SilentlyContinue
    Invoke-Checked cargo @("tauri", "build", "--config", "packaging/tauri.windows.bundle.json", "--bundles", "nsis,msi", "--", "--locked")
    foreach ($Installer in @(
        @{ Pattern = "target\release\bundle\nsis\*-setup.exe"; Name = "LivePhoto-Studio-windows-x64-setup.exe" },
        @{ Pattern = "target\release\bundle\msi\*.msi"; Name = "LivePhoto-Studio-windows-x64.msi" }
    )) {
        $Built = @(Get-ChildItem $Installer.Pattern)
        if ($Built.Count -ne 1) { throw "Expected one file at $($Installer.Pattern), found $($Built.Count)" }
        Copy-Item $Built[0].FullName (Join-Path $DistDir $Installer.Name)
    }
} else {
    Write-Host "==> Tauri CLI not found, building portable app with bundled FFmpeg..."
    Invoke-Checked cargo @("build", "--locked", "--release", "-p", "livephoto-studio")
    Copy-Item "target\release\livephoto-studio.exe" (Join-Path $DistDir "LivePhoto Studio.exe")
    # The command line, for scripts
    Copy-Item "target\release\livephoto.exe" (Join-Path $DistDir "livephoto.exe")
    $PortableBin = Join-Path $DistDir "binaries"
    New-Item -ItemType Directory -Force -Path $PortableBin | Out-Null
    Copy-Item $FfmpegExe $PortableBin -Force
    Copy-Item $FfprobeExe $PortableBin -Force
    Copy-Item $FfmpegLicense $PortableBin -Force
}

Get-ChildItem $DistDir | Format-Table Name, Length
