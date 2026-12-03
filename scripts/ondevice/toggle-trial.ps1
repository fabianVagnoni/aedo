# One acoustic-loopback dictation driven by the app's own remote-control flag
# (--toggle-transcription) instead of the hotkey: start, play the WAV through
# the speakers, stop, then wait for the result in the log.
# Usage: toggle-trial.ps1 -Wav <file.wav> [-LeadMs 600] [-TailMs 400]
param(
    [Parameter(Mandatory = $true)][string]$Wav,
    [int]$LeadMs = 600,
    [int]$TailMs = 400,
    [int]$TimeoutS = 40
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\..\src-tauri\target\debug\handy.exe'
$log = Join-Path $env:LOCALAPPDATA 'com.localvoice.app\logs\handy.log'
$before = (Get-Content $log).Count

$player = New-Object System.Media.SoundPlayer (Resolve-Path $Wav).Path
$player.Load()
$sw = [Diagnostics.Stopwatch]::StartNew()
Start-Process -FilePath $exe -ArgumentList '--toggle-transcription' -Wait -WindowStyle Hidden
$tStart = $sw.ElapsedMilliseconds
Start-Sleep -Milliseconds $LeadMs
$player.PlaySync()
Start-Sleep -Milliseconds $TailMs
$tStop = $sw.ElapsedMilliseconds
Start-Process -FilePath $exe -ArgumentList '--toggle-transcription' -Wait -WindowStyle Hidden
$tStopDone = $sw.ElapsedMilliseconds
$player.Dispose()

$lines = @()
while ($sw.Elapsed.TotalSeconds -lt $TimeoutS) {
    $lines = Get-Content $log | Select-Object -Skip $before
    if ($lines | Select-String -SimpleMatch 'TranscribeAction::stop completed') { break }
    Start-Sleep -Milliseconds 200
}
Start-Sleep -Milliseconds 800
$lines = @(Get-Content $log | Select-Object -Skip $before)
$m = $lines | Select-String 'Transcription result: (.*)$' | Select-Object -Last 1
$w = $lines | Select-String 'Saved WAV file: "(.*)"' | Select-Object -Last 1
[pscustomobject]@{
    StartToggleMs = $tStart
    StopIssuedMs  = $tStop
    StopToggleMs  = $tStopDone
    Result        = $(if ($m) { $m.Matches[0].Groups[1].Value } else { '' })
    Wav           = $(if ($w) { $w.Matches[0].Groups[1].Value -replace '\\\\', '\' } else { '' })
    Lines         = $lines
}
