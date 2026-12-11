# Builds Local Voice's MSIX package for the Microsoft Store from a release build.
#
#   build.ps1 -AppDir <cargo target>\release -Out <file>.msix
#             [-Name ... -Publisher ... -PublisherDisplayName ...] [-StageOnly]
#
# -AppDir is the folder `bun run tauri build` leaves handy.exe and resources\ in. The
# DLLs come from src-tauri\transcribe-libs, as in the NSIS install: transcribe, ggml and
# the VC++ runtime when HANDY_VC_REDIST_DIRS was set. The package holds the same files
# as the NSIS install.
#
# For the Store, -Name, -Publisher and -PublisherDisplayName are the values Partner
# Center shows under Product identity. The defaults are for a package tested on this PC.
# Upload the .msix unsigned: the Store signs it.
#
# -StageOnly stops after the folder is staged. On a PC in Developer Mode,
# `Add-AppxPackage -Register <stage>\AppxManifest.xml` then installs it without signing.
param(
    [Parameter(Mandatory)][string]$AppDir,
    [Parameter(Mandatory)][string]$Out,
    [string]$Name = "LocalVoice.Dev",
    [string]$Publisher = "CN=Local Voice Dev",
    [string]$PublisherDisplayName = "Local Voice",
    [switch]$StageOnly
)
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$srcTauri = Resolve-Path "$here\..\.."

# The version is Tauri's, with the fourth number MSIX requires (the Store wants it 0).
$conf = Get-Content "$srcTauri\tauri.conf.json" -Raw | ConvertFrom-Json
$version = "$($conf.version).0"

$stage = Join-Path ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($Out))) "msix-stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\Assets" | Out-Null

Copy-Item "$AppDir\handy.exe" $stage
# The DLLs the NSIS installer ships (tauri.windows.conf.json maps transcribe-libs to the
# install folder): build.rs stages transcribe, ggml and the VC++ runtime there.
Copy-Item "$srcTauri\transcribe-libs\*.dll" $stage
Copy-Item "$AppDir\resources" "$stage\resources" -Recurse
foreach ($vc in "msvcp140.dll", "vcruntime140.dll") {
    if (-not (Test-Path "$stage\$vc")) {
        throw "$vc is not in ${AppDir}: build with HANDY_VC_REDIST_DIRS set (packaging\build-release.ps1 does), or PCs without the VC++ runtime can't load transcribe.dll."
    }
}
foreach ($logo in "Square150x150Logo.png", "Square44x44Logo.png", "StoreLogo.png") {
    Copy-Item "$srcTauri\icons\$logo" "$stage\Assets\$logo"
}

$manifest = (Get-Content "$here\AppxManifest.xml" -Raw).
    Replace("{{NAME}}", $Name).
    Replace("{{PUBLISHER}}", [Security.SecurityElement]::Escape($Publisher)).
    Replace("{{PUBLISHER_DISPLAY_NAME}}", [Security.SecurityElement]::Escape($PublisherDisplayName)).
    Replace("{{VERSION}}", $version)
Set-Content -Path "$stage\AppxManifest.xml" -Value $manifest -Encoding utf8

if ($StageOnly) { "staged $version in $stage"; return }

$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw "makeappx.exe not found: install the Windows 10/11 SDK." }
& $sdk.FullName pack /o /d $stage /p $Out | Select-Object -Last 2
if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
"built $Out ($version)"
