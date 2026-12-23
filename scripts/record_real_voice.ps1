# Records the real-voice half of the vocabulary bench (spec 7.5, issues #7 and #9).
#
# Shows each sentence of scripts/vocab_real_voice.json, records it from the default microphone
# as 16 kHz mono 16-bit WAV, and saves it as .bench/vocab/clips/real_<speaker>_<clip>.wav.
# Recordings already there are skipped, so it can be stopped and run again. The folder is
# git-ignored: recordings stay on this machine.
#
#   powershell -ExecutionPolicy Bypass -File scripts\record_real_voice.ps1 -Speaker owner
#
# Read each sentence as you would dictate it, at your normal pace. Names are said the way you
# would say them; there is no wrong pronunciation.
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[a-z0-9]+$')]
    [string]$Speaker,
    [string]$Clips = (Join-Path $PSScriptRoot '..\.bench\vocab\clips')
)
$ErrorActionPreference = 'Stop'

Add-Type -Namespace RealVoice -Name Mci -MemberDefinition @'
[DllImport("winmm.dll", CharSet = CharSet.Unicode)]
public static extern int mciSendString(string command, System.Text.StringBuilder returned, int length, System.IntPtr callback);
[DllImport("winmm.dll", CharSet = CharSet.Unicode)]
public static extern bool mciGetErrorString(int error, System.Text.StringBuilder text, int length);
'@

function Send-Mci([string]$Command) {
    $code = [RealVoice.Mci]::mciSendString($Command, $null, 0, [IntPtr]::Zero)
    if ($code -ne 0) {
        $text = New-Object System.Text.StringBuilder 256
        [void][RealVoice.Mci]::mciGetErrorString($code, $text, 256)
        throw "MCI '$($Command.Split(' ')[0])' failed: $text"
    }
}

function Save-Recording([string]$Path) {
    Send-Mci 'open new type waveaudio alias realvoice'
    try {
        Send-Mci 'set realvoice time format ms bitspersample 16 channels 1 samplespersec 16000 bytespersec 32000 alignment 2'
        Send-Mci 'record realvoice'
        [void](Read-Host '  Recording... press Enter when you have finished the sentence')
        Send-Mci 'stop realvoice'
        Send-Mci "save realvoice `"$Path`""
    }
    finally {
        [void][RealVoice.Mci]::mciSendString('close realvoice', $null, 0, [IntPtr]::Zero)
    }
}

$root = Join-Path $PSScriptRoot '..'
$kit = Get-Content (Join-Path $PSScriptRoot 'vocab_real_voice.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$fixtures = Get-Content (Join-Path $PSScriptRoot 'vocab_fixtures.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$text = @{}
foreach ($clip in $fixtures.clips) { $text[$clip.id] = $clip.text }
New-Item -ItemType Directory -Force $Clips | Out-Null

$total = $kit.clips.Count
$n = 0
foreach ($id in $kit.clips) {
    $n++
    $out = Join-Path $Clips "real_${Speaker}_$id.wav"
    if (Test-Path $out) { continue }
    while ($true) {
        Write-Host ''
        Write-Host "[$n/$total] $($text[$id])" -ForegroundColor Cyan
        $go = Read-Host '  Enter to start recording (s = skip, q = quit)'
        if ($go -eq 'q') { Write-Host 'Stopped. Run it again to go on where you left off.'; exit 0 }
        if ($go -eq 's') { break }
        Save-Recording $out
        $next = Read-Host '  Saved. Enter for the next sentence, r to record this one again'
        if ($next -ne 'r') { break }
        Remove-Item $out
    }
}
$done = @(Get-ChildItem $Clips -Filter "real_${Speaker}_*.wav").Count
Write-Host ''
Write-Host "Done: $done of $total sentences recorded for '$Speaker' in $Clips." -ForegroundColor Green
