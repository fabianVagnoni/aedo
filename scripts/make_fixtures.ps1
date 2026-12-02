# Generates the speech fixtures in src-tauri/tests/fixtures/speech/ using Kokoro
# (kokoro-onnx). Creates a venv in .bench/venv on first run (git-ignored) and
# installs the pinned, hash-verified packages from scripts/requirements-fixtures.txt.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/make_fixtures.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $root '.bench\venv'
$py = Join-Path $venv 'Scripts\python.exe'
$requirements = Join-Path $PSScriptRoot 'requirements-fixtures.txt'

# -I: isolated mode, so nothing in the cwd or downloaded folders is imported.
function Test-Deps {
    if (-not (Test-Path $py)) { return $false }
    try { & $py -I -c 'import kokoro_onnx, scipy, numpy' 2>$null } catch { return $false }
    return ($LASTEXITCODE -eq 0)
}

if (-not (Test-Deps)) {
    if (-not (Test-Path $py)) {
        try { & py -3 -m venv $venv 2>$null } catch { }
        if (-not (Test-Path $py)) {
            $fallback = Join-Path $env:LOCALAPPDATA 'Programs\Python\Python313\python.exe'
            & $fallback -m venv $venv
            if ($LASTEXITCODE -ne 0) { throw 'venv creation failed' }
        }
    }
    & $py -m pip install --quiet --require-hashes -r $requirements
    if ($LASTEXITCODE -ne 0) { throw 'pip install failed' }
    if (-not (Test-Deps)) { throw 'dependencies still not importable after install' }
}

& $py -I (Join-Path $PSScriptRoot 'make_fixtures.py')
if ($LASTEXITCODE -ne 0) { throw 'make_fixtures.py failed' }
