# Builds what Local Voice ships on Windows: the NSIS installer, published on GitHub
# Releases as LocalVoice-Setup.exe (the name the download page links to), and, with
# -Msix, the Microsoft Store package. Needs what BUILD.md lists on PATH: bun, Rust,
# CMake and the Vulkan SDK.
#
#   build-release.ps1 [-Msix [-MsixName ... -MsixPublisher ... -MsixPublisherDisplayName ...]]
#
# The -Msix* values are Partner Center's Product identity; without them the package is
# for testing on this PC (see msix\build.ps1).
param(
    [switch]$Msix,
    [string]$MsixName,
    [string]$MsixPublisher,
    [string]$MsixPublisherDisplayName
)
$ErrorActionPreference = "Stop"
$repo = Resolve-Path "$PSScriptRoot\..\.."

# transcribe.dll and the ggml backends need the VC++ runtime (MSVCP140, VCRUNTIME140),
# and a fresh Windows may not have it. build.rs copies it next to the app when
# HANDY_VC_REDIST_DIRS names Visual Studio's redistributable folders.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$redist = Get-ChildItem "$vs\VC\Redist\MSVC" -Directory | Where-Object { $_.Name -match '^\d+(\.\d+)+$' } |
    Sort-Object { [version]$_.Name } | Select-Object -Last 1
if (-not $redist) { throw "No VC++ redistributable under $vs\VC\Redist\MSVC" }
$crt = Get-ChildItem "$($redist.FullName)\x64" -Directory -Filter "Microsoft.VC*.CRT" | Select-Object -First 1
$omp = Get-ChildItem "$($redist.FullName)\x64" -Directory -Filter "Microsoft.VC*.OpenMP" | Select-Object -First 1
$env:HANDY_VC_REDIST_DIRS = (@($crt, $omp) | Where-Object { $_ } | ForEach-Object { $_.FullName }) -join ";"
"VC++ runtime from $($env:HANDY_VC_REDIST_DIRS)"

Push-Location $repo
try {
    bun run tauri build
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed ($LASTEXITCODE)" }
} finally { Pop-Location }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$repo\src-tauri\target" }
$release = "$target\release"
# The download page links to releases/latest/download/LocalVoice-Setup.exe, so every
# release carries the installer under this one name.
$setup = Get-ChildItem "$release\bundle\nsis\*_x64-setup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
Copy-Item $setup.FullName "$release\bundle\nsis\LocalVoice-Setup.exe" -Force
if ($Msix) {
    $version = (Get-Content "$repo\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
    $msix = @{ AppDir = $release; Out = "$release\bundle\msix\Local Voice_${version}_x64.msix" }
    if ($MsixName) { $msix.Name = $MsixName }
    if ($MsixPublisher) { $msix.Publisher = $MsixPublisher }
    if ($MsixPublisherDisplayName) { $msix.PublisherDisplayName = $MsixPublisherDisplayName }
    New-Item -ItemType Directory -Force "$release\bundle\msix" | Out-Null
    & "$PSScriptRoot\msix\build.ps1" @msix
}
Get-ChildItem "$release\bundle\nsis\*.exe", "$release\bundle\msix\*.msix" -ErrorAction SilentlyContinue |
    ForEach-Object { "{0}  {1:N1} MB" -f $_.FullName, ($_.Length / 1MB) }
