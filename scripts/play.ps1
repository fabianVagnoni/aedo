# Plays a WAV synchronously through the default output device.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/play.ps1 <file.wav>
param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
$full = (Resolve-Path -LiteralPath $Path).Path
$player = New-Object System.Media.SoundPlayer $full
try { $player.PlaySync() } finally { $player.Dispose() }
