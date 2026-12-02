# Generates the speech fixtures in src-tauri/tests/fixtures/speech/ using Kokoro
# (kokoro-onnx). Creates a venv in .bench/venv on first run (git-ignored).
# Usage: powershell -ExecutionPolicy Bypass -File scripts/make_fixtures.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.bench\venv'
$py = Join-Path $venv 'Scripts\python.exe'

if (-not (Test-Path $py)) {
    $base = (Get-Command python -ErrorAction SilentlyContinue).Source
    if (-not $base) { $base = Join-Path $env:LOCALAPPDATA 'Programs\Python\Python313\python.exe' }
    & $base -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'venv creation failed' }
    & $py -m pip install --quiet kokoro-onnx==0.6.1 scipy numpy
    if ($LASTEXITCODE -ne 0) { throw 'pip install failed' }
}

# -I: isolated mode, so nothing in the cwd or downloaded folders is imported.
& $py -I (Join-Path $PSScriptRoot 'make_fixtures.py')
if ($LASTEXITCODE -ne 0) { throw 'make_fixtures.py failed' }
