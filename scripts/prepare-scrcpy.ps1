param(
    [Parameter(Mandatory = $true)]
    [string]$ScrcpyDir
)

$ErrorActionPreference = "Stop"
$destDir = Join-Path $PSScriptRoot "..\assets"
New-Item -ItemType Directory -Force -Path $destDir | Out-Null

$required = @(
    "adb.exe",
    "AdbWinApi.dll",
    "AdbWinUsbApi.dll",
    "avcodec-63.dll",
    "avformat-63.dll",
    "avutil-61.dll",
    "libusb-1.0.dll",
    "scrcpy-server",
    "scrcpy.exe",
    "SDL3.dll",
    "swresample-7.dll"
)

$paths = $required | ForEach-Object {
    $p = Join-Path $ScrcpyDir $_
    if (!(Test-Path $p)) { throw "Missing required file: $p" }
    $p
}

$zipPath = Join-Path $destDir "scrcpy-bundle.zip"
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path $paths -DestinationPath $zipPath -CompressionLevel Optimal
Write-Output "Created $zipPath ($((Get-Item $zipPath).Length) bytes)"
