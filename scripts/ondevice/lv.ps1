# Dot-source to load the on-device helpers: . scripts/ondevice/lv.ps1
# Exposes the LV.Native / LV.Audio / LV.VDesk types from OnDevice.cs and
# makes the process per-monitor DPI aware so window rects are physical pixels.
$src = Join-Path $PSScriptRoot 'OnDevice.cs'
if (-not ('LV.Native' -as [type])) {
    Add-Type -Path $src -ReferencedAssemblies System.Drawing
}
[LV.Native]::DpiAware()

# Virtual keys used by the checks.
$VK = @{ LCtrl = 0xA2; LWin = 0x5B; Right = 0x27; Left = 0x25; D = 0x44; F4 = 0x73; Esc = 0x1B; A = 0x41; Del = 0x2E; W = 0x57 }

# The app process is the oldest handy.exe; later ones are its transcription worker.
function Get-LvApp { Get-Process handy -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*local-voice*' } | Sort-Object StartTime | Select-Object -First 1 }

function Get-LvOverlay {
    $app = Get-LvApp
    if (-not $app) { return $null }
    [LV.Native]::TopWindows([uint32]$app.Id) | Where-Object { $_.Title -eq 'Recording' } | Select-Object -First 1
}

function Get-LvNotepad {
    $np = Get-Process notepad -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
    if (-not $np) { return $null }
    $h = $np.MainWindowHandle
    [pscustomobject]@{ Hwnd = $h; Edit = [LV.Native]::FindChild($h, 'RichEditD2DPT'); Pid = $np.Id }
}
