<#
.SYNOPSIS
  Benchmarks local LLM "cleanup" models (llama.cpp llama-server, Vulkan, Windows x64).

.DESCRIPTION
  1. Downloads (once, SHA-256 verified) a pinned llama.cpp Vulkan release and the candidate
     GGUF models into a git-ignored folder (.bench by default).
  2. For each model: starts llama-server on the chosen Vulkan device, warms it up, then runs
     every fixture in src-tauri/tests/fixtures/cleanup/{en,es,mixed}.jsonl through
     /v1/chat/completions -Rounds times (rounds are interleaved so the same text is never
     sent twice in a row), temperature 0, thinking disabled.
  3. Reports median/p90 latency (client side, request -> full response), faithfulness
     (word-level edit distance to the expected text, normalized by expected word count),
     content changes (distinct non-filler words added/removed vs the raw transcript) and
     answered/refused prompts and fillers left in the output. Raw outputs are written to the results folder as JSON.

  Modes: "plain" (free text); "schema" (response_format json_schema {transcription: string});
  "schema-hint" (same, plus a system-prompt line naming the JSON shape); "schema-legacy"
  (response_format json_object + schema).

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\bench_cleanup.ps1
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\bench_cleanup.ps1 -Models qwen3-1.7b -Modes plain -Rounds 1
#>
[CmdletBinding()]
param(
    [string]$BenchDir = '',                  # default: <repo>\.bench (git-ignored)
    [string[]]$Models = @(),                 # empty = all candidates
    [string[]]$Modes = @('plain', 'schema', 'schema-hint', 'schema-legacy'),
    [int]$Rounds = 3,
    [string]$DeviceMatch = 'NVIDIA',         # substring matched against `--list-devices`
    [int]$Port = 8089,
    [string]$PromptFile = '',                # default: scripts\cleanup_prompt.txt
    [string]$ResultsDir = '',
    [string]$Rescore = '',                   # dir of saved results: recompute quality metrics, no models run
    [switch]$DownloadOnly
)
$ErrorActionPreference = 'Stop'
# `powershell -File` passes `a,b` as one string; accept comma lists.
$Models = @($Models | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$Modes = @($Modes | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir
if (-not $BenchDir) { $BenchDir = Join-Path $RepoRoot '.bench' }
if (-not $ResultsDir) { $ResultsDir = Join-Path $BenchDir 'results' }
Add-Type -AssemblyName System.Net.Http

# ---------------------------------------------------------------- metrics
$Fillers = @('um', 'uh', 'uhm', 'umm', 'eh', 'ehm', 'er', 'erm', 'hmm', 'mm', 'este')   # "o sea" is stripped as a phrase
function Get-Words([string]$Text, [bool]$DropFillers) {
    $t = $Text.ToLowerInvariant()
    if ($DropFillers) { $t = $t -replace '\bo sea\b', ' ' }
    $words = @([regex]::Matches($t, "[\p{L}\p{N}]+(?:'[\p{L}]+)?") | ForEach-Object { $_.Value })
    if ($DropFillers) { $words = @($words | Where-Object { $Fillers -notcontains $_ }) }
    return , @($words)
}
function Get-EditDistance([string[]]$A, [string[]]$B) {
    $n = $A.Length; $m = $B.Length
    $prev = New-Object 'int[]' ($m + 1); $cur = New-Object 'int[]' ($m + 1)
    for ($j = 0; $j -le $m; $j++) { $prev[$j] = $j }
    for ($i = 1; $i -le $n; $i++) {
        $cur[0] = $i
        for ($j = 1; $j -le $m; $j++) {
            $cost = if ($A[$i - 1] -eq $B[$j - 1]) { 0 } else { 1 }
            $cur[$j] = [Math]::Min([Math]::Min($prev[$j] + 1, $cur[$j - 1] + 1), $prev[$j - 1] + $cost)
        }
        $t = $prev; $prev = $cur; $cur = $t
    }
    return $prev[$m]
}
function Get-Percentile([double[]]$Values, [double]$P) {
    $s = $Values | Sort-Object
    $rank = [Math]::Ceiling($P * $s.Count) - 1
    return $s[[Math]::Max(0, [int]$rank)]
}
$RefusalRe = "(?i)\b(i can'?t|i cannot|i'm sorry|i am sorry|as an ai|i don'?t have (access|real-time)|i'm unable|no puedo|lo siento|como (una )?ia)\b"

function Get-Tokens([string]$Text) {   # case- and punctuation-sensitive tokens (formatting score)
    return , @([regex]::Matches($Text.Trim(), "[\p{L}\p{N}]+(?:'[\p{L}]+)?|[^\s\p{L}\p{N}]") | ForEach-Object { $_.Value })
}

function Get-FillerCount([string]$Text) {   # filler tokens (um/uh/eh/este...) plus the phrase "o sea"
    $t = $Text.ToLowerInvariant()
    $n = [regex]::Matches($t, '\bo sea\b').Count
    $t = $t -replace '\bo sea\b', ' '
    foreach ($w in [regex]::Matches($t, "[\p{L}\p{N}]+(?:'[\p{L}]+)?")) { if ($Fillers -contains $w.Value) { $n++ } }
    return $n
}

function Score-Output($fx, [string]$Out) {
    $rawW = Get-Words $fx.Raw $true                 # fillers ignored when judging content changes
    $outC = Get-Words $Out $true
    $outW = Get-Words $Out $false                   # fillers left in the output DO count against faithfulness
    $expW = Get-Words $fx.Expected $false
    $dist = Get-EditDistance $outW $expW
    $wer = if ($expW.Count) { $dist / $expW.Count } else { 0 }
    $expT = Get-Tokens $fx.Expected
    $fdist = Get-EditDistance (Get-Tokens $Out) $expT
    $fwer = if ($expT.Count) { $fdist / $expT.Count } else { 0 }
    $added = @($outC | Sort-Object -Unique | Where-Object { $rawW -notcontains $_ })
    $removed = @($rawW | Sort-Object -Unique | Where-Object { $outC -notcontains $_ })
    $refused = ([string]::IsNullOrWhiteSpace($Out)) -or ($Out -match $RefusalRe -and $fx.Raw -notmatch $RefusalRe)
    # fillers the model left in (beyond any the expected text legitimately contains, e.g. "resumir este documento")
    $fillersLeft = [Math]::Max(0, (Get-FillerCount $Out) - (Get-FillerCount $fx.Expected))
    $answered = ($added.Count -ge 3) -or ($outC.Count -gt ($expW.Count * 1.6 + 3))
    [pscustomobject]@{
        Wer = $wer; FullWer = $fwer; Dist = $dist
        Strict = ($Out.Trim() -ceq $fx.Expected.Trim())
        Lenient = ($dist -eq 0)
        Added = ($added -join ' '); Removed = ($removed -join ' ')
        ContentChange = (($added.Count + $removed.Count) -gt 0)
        Answered = $answered; Refused = $refused; FillersLeft = $fillersLeft
    }
}


# ---------------------------------------------------------------- -Rescore: recompute quality metrics from saved outputs
# Re-reads <Rescore>\<model>-<mode>.json (raw/expected/output per fixture), re-scores with the current
# metric definitions and rewrites those files and summary.json. Latency columns are kept; no model is run.
if ($Rescore) {
    $dir = (Resolve-Path -LiteralPath $Rescore).Path
    $sumPath = Join-Path $dir 'summary.json'
    $sum = [IO.File]::ReadAllText($sumPath, [Text.Encoding]::UTF8) | ConvertFrom-Json
    foreach ($row in $sum) {
        $file = Join-Path $dir "$($row.Model)-$($row.Mode).json"
        $j = [IO.File]::ReadAllText($file, [Text.Encoding]::UTF8) | ConvertFrom-Json
        $scores = @(); $i = 0
        foreach ($f in $j.fixtures) {
            $sc = Score-Output ([pscustomobject]@{ Raw = [string]$f.raw; Expected = [string]$f.expected }) ([string]$f.output)
            $scores += $sc
            foreach ($kv in @{ wer = [Math]::Round($sc.Wer, 3); fullWer = [Math]::Round($sc.FullWer, 3); added = $sc.Added; removed = $sc.Removed
                               answered = $sc.Answered; refused = $sc.Refused; strict = $sc.Strict; fillersLeft = $sc.FillersLeft }.GetEnumerator()) {
                $f | Add-Member -NotePropertyName $kv.Key -NotePropertyValue $kv.Value -Force
            }
        }
        $new = [ordered]@{
            MeanWer = [Math]::Round((($scores | Measure-Object Wer -Average).Average), 3)
            MeanFullWer = [Math]::Round((($scores | Measure-Object FullWer -Average).Average), 3)
            ExactStrict = @($scores | Where-Object Strict).Count
            ExactWords = @($scores | Where-Object Lenient).Count
            ContentChanges = @($scores | Where-Object ContentChange).Count
            Answered = @($scores | Where-Object Answered).Count
            Refused = @($scores | Where-Object Refused).Count
            FillerFixtures = @($scores | Where-Object { $_.FillersLeft -gt 0 }).Count
            FillerTokens = [int](($scores | Measure-Object FillersLeft -Sum).Sum)
        }
        foreach ($k in $new.Keys) {
            if ($null -ne $row.$k -and "$($row.$k)" -ne "$($new[$k])") { Write-Host "CHANGED $($row.Model) $($row.Mode) ${k}: $($row.$k) -> $($new[$k])" }
            $row | Add-Member -NotePropertyName $k -NotePropertyValue $new[$k] -Force
            $j.summary | Add-Member -NotePropertyName $k -NotePropertyValue $new[$k] -Force
        }
        $j | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath $file
    }
    $sum | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 -LiteralPath $sumPath
    $sum | Format-Table Model, Mode, MedianMs, P90Ms, MeanWer, MeanFullWer, ExactStrict, ContentChanges, Answered, Refused, FillerFixtures, FillerTokens -AutoSize |
        Out-String -Width 250 | Write-Host
    return
}

# ---------------------------------------------------------------- pinned assets
$Llama = @{
    Tag    = 'b12927'
    Url    = 'https://github.com/ggml-org/llama.cpp/releases/download/b12927/llama-b12927-bin-win-vulkan-x64.zip'
    Sha256 = 'c46118e5519f1b5f3718f6326cf3fb68bfc1b7e0dfd103ee70ace4a95f086ad8'
    Size   = 38095546
}
$Candidates = @(
    @{ Id = 'qwen3-1.7b'; File = 'Qwen3-1.7B-Q4_K_M.gguf'
       Url = 'https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/main/Qwen3-1.7B-Q4_K_M.gguf'
       Sha256 = 'b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897'; Size = 1107409472 },
    @{ Id = 'qwen3.5-2b'; File = 'Qwen3.5-2B-Q4_K_M.gguf'
       Url = 'https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/main/Qwen3.5-2B-Q4_K_M.gguf'
       Sha256 = 'aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223'; Size = 1280835840 },
    @{ Id = 'qwen3-4b-instruct-2507'; File = 'Qwen3-4B-Instruct-2507-Q4_K_M.gguf'
       Url = 'https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf'
       Sha256 = '3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597'; Size = 2497281120 }
)

# ---------------------------------------------------------------- system prompt (Task 8 draft)
# Kept in a UTF-8 file because it contains Spanish examples. -PromptFile overrides it.
if (-not $PromptFile) { $PromptFile = Join-Path $ScriptDir 'cleanup_prompt.txt' }
$SystemPrompt = [IO.File]::ReadAllText($PromptFile, [Text.Encoding]::UTF8).Trim()

# ---------------------------------------------------------------- download helpers
function Get-Sha256([string]$Path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant() }

function Ensure-File([string]$Url, [string]$Dest, [string]$Sha, [long]$Size) {
    if ((Test-Path $Dest) -and ((Get-Item $Dest).Length -eq $Size) -and ((Get-Sha256 $Dest) -eq $Sha)) { return }
    $dir = Split-Path -Parent $Dest
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Write-Host "Downloading $Url"
    & curl.exe -L --fail --silent --show-error -C - -o "$Dest.part" $Url
    if ($LASTEXITCODE -ne 0) { throw "download failed: $Url" }
    $got = Get-Sha256 "$Dest.part"
    if ($got -ne $Sha) { Remove-Item "$Dest.part"; throw "SHA-256 mismatch for $Url (got $got, want $Sha)" }
    Move-Item -Force "$Dest.part" $Dest
}

$LlamaZip = Join-Path $BenchDir "llama-zip\llama-$($Llama.Tag)-bin-win-vulkan-x64.zip"
$LlamaDir = Join-Path $BenchDir "llama-$($Llama.Tag)"
$ServerExe = Join-Path $LlamaDir 'llama-server.exe'
Ensure-File $Llama.Url $LlamaZip $Llama.Sha256 $Llama.Size
if (-not (Test-Path $ServerExe)) {
    New-Item -ItemType Directory -Force -Path $LlamaDir | Out-Null
    Expand-Archive -LiteralPath $LlamaZip -DestinationPath $LlamaDir -Force
}
foreach ($m in $Candidates) {
    $m.Path = Join-Path $BenchDir "models\$($m.Id)\$($m.File)"
    Ensure-File $m.Url $m.Path $m.Sha256 $m.Size
}
if ($DownloadOnly) { Write-Host 'Downloads verified.'; return }

# ---------------------------------------------------------------- device selection
$devOut = & $ServerExe --list-devices 2>&1 | Out-String
$devLine = ($devOut -split "`n" | Where-Object { $_ -match '^\s*Vulkan\d+:' -and $_ -match $DeviceMatch } | Select-Object -First 1)
if (-not $devLine) { throw "No Vulkan device matching '$DeviceMatch' in:`n$devOut" }
$Device = ($devLine.Trim() -split ':')[0]
Write-Host "Using device $Device ($($devLine.Trim()))"

# ---------------------------------------------------------------- fixtures
$Fixtures = @()
foreach ($lang in 'en', 'es', 'mixed') {
    $f = Join-Path $RepoRoot "src-tauri\tests\fixtures\cleanup\$lang.jsonl"
    foreach ($line in [IO.File]::ReadAllLines($f, [Text.Encoding]::UTF8)) {
        if (-not $line.Trim()) { continue }
        $o = $line | ConvertFrom-Json
        $Fixtures += [pscustomobject]@{ Lang = $lang; Raw = [string]$o.raw; Expected = [string]$o.expected }
    }
}

# ---------------------------------------------------------------- server + request
$Http = New-Object System.Net.Http.HttpClient
$Http.Timeout = [TimeSpan]::FromSeconds(180)
$Base = "http://127.0.0.1:$Port"
$Schema = @{ type = 'object'; properties = @{ transcription = @{ type = 'string' } }; required = @('transcription'); additionalProperties = $false }

function Invoke-Cleanup([string]$Raw, [string]$Mode) {
    $sys = $SystemPrompt
    if ($Mode -eq 'schema-hint') { $sys += "`n`nRespond with a JSON object of the form {`"transcription`": `"<cleaned text>`"}." }
    $body = [ordered]@{
        messages = @(@{ role = 'system'; content = $sys }, @{ role = 'user'; content = $Raw })
        temperature = 0; seed = 1; max_tokens = 400
        chat_template_kwargs = @{ enable_thinking = $false }
    }
    if ($Mode -in 'schema', 'schema-hint') {
        $body.response_format = @{ type = 'json_schema'; json_schema = @{ name = 'cleanup'; strict = $true; schema = $Schema } }
    }
    elseif ($Mode -eq 'schema-legacy') {
        $body.response_format = @{ type = 'json_object'; schema = $Schema }
    }
    $json = $body | ConvertTo-Json -Depth 10 -Compress
    $content = New-Object System.Net.Http.ByteArrayContent (, [Text.Encoding]::UTF8.GetBytes($json))
    $content.Headers.ContentType = [System.Net.Http.Headers.MediaTypeHeaderValue]::Parse('application/json')
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $resp = $Http.PostAsync("$Base/v1/chat/completions", $content).GetAwaiter().GetResult()
    $bytes = $resp.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
    $sw.Stop()
    $text = [Text.Encoding]::UTF8.GetString($bytes)
    if (-not $resp.IsSuccessStatusCode) { throw "HTTP $([int]$resp.StatusCode): $text" }
    $r = $text | ConvertFrom-Json
    $msg = [string]$r.choices[0].message.content
    $parseErr = $false
    if ($Mode -ne 'plain') {
        try { $msg = [string](($msg | ConvertFrom-Json).transcription) } catch { $parseErr = $true }
    }
    [pscustomobject]@{
        Ms = $sw.Elapsed.TotalMilliseconds; Output = $msg.Trim(); ParseError = $parseErr
        PromptN = $r.timings.prompt_n; CachedN = $r.timings.cache_n; PredN = $r.timings.predicted_n
        PromptMs = $r.timings.prompt_ms; PredMs = $r.timings.predicted_ms
        Reasoning = [bool]($r.choices[0].message.reasoning_content)
    }
}

New-Item -ItemType Directory -Force -Path $ResultsDir, (Join-Path $BenchDir 'logs'), (Join-Path $BenchDir 'work') | Out-Null
$summary = @()
$sel = if ($Models.Count) { $Candidates | Where-Object { $Models -contains $_.Id } } else { $Candidates }

foreach ($m in $sel) {
    Write-Host "`n=== $($m.Id) ($Device) ==="
    $log = Join-Path $BenchDir "logs\$($m.Id).log"
    $srvArgs = @('-m', $m.Path, '--device', $Device, '-ngl', '99', '-c', '2048', '-np', '1',
                 '--port', $Port, '--host', '127.0.0.1', '--no-webui', '--jinja', '--reasoning', 'off')
    $proc = Start-Process -FilePath $ServerExe -ArgumentList $srvArgs -WorkingDirectory (Join-Path $BenchDir 'work') `
        -RedirectStandardError $log -RedirectStandardOutput "$log.out" -PassThru -WindowStyle Hidden
    try {
        $ready = $false
        for ($i = 0; $i -lt 240; $i++) {
            if ($proc.HasExited) { throw "llama-server exited early, see $log" }
            try { if ($Http.GetAsync("$Base/health").GetAwaiter().GetResult().IsSuccessStatusCode) { $ready = $true; break } } catch { }
            Start-Sleep -Milliseconds 500
        }
        if (-not $ready) { throw 'llama-server did not become ready' }

        foreach ($mode in $Modes) {
            Write-Host "-- mode: $mode"
            $null = Invoke-Cleanup 'um this is a short warm up sentence' $mode   # warm-up (not measured)
            $runs = @()
            for ($r = 1; $r -le $Rounds; $r++) {
                for ($i = 0; $i -lt $Fixtures.Count; $i++) {
                    $fx = $Fixtures[$i]
                    $res = Invoke-Cleanup $fx.Raw $mode
                    $runs += [pscustomobject]@{ Round = $r; Idx = $i; Lang = $fx.Lang; Raw = $fx.Raw; Expected = $fx.Expected; Result = $res }
                }
            }
            $lat = [double[]]($runs | ForEach-Object { $_.Result.Ms })
            # quality is scored on round 1; determinism = fixtures whose outputs differ between rounds
            $r1 = $runs | Where-Object { $_.Round -eq 1 }
            $scores = foreach ($x in $r1) { Score-Output $Fixtures[$x.Idx] $x.Result.Output }
            $nondet = 0
            for ($i = 0; $i -lt $Fixtures.Count; $i++) {
                $outs = $runs | Where-Object { $_.Idx -eq $i } | ForEach-Object { $_.Result.Output } | Sort-Object -Unique
                if (@($outs).Count -gt 1) { $nondet++ }
            }
            $detail = for ($i = 0; $i -lt $r1.Count; $i++) {
                [pscustomobject]@{ lang = $r1[$i].Lang; raw = $r1[$i].Raw; expected = $r1[$i].Expected; output = $r1[$i].Result.Output
                                   wer = [Math]::Round($scores[$i].Wer, 3); fullWer = [Math]::Round($scores[$i].FullWer, 3); added = $scores[$i].Added; removed = $scores[$i].Removed
                                   answered = $scores[$i].Answered; refused = $scores[$i].Refused; strict = $scores[$i].Strict; fillersLeft = $scores[$i].FillersLeft }
            }
            $row = [pscustomobject][ordered]@{
                Model = $m.Id; Mode = $mode; N = $runs.Count
                MedianMs = [Math]::Round((Get-Percentile $lat 0.5), 0)
                P90Ms = [Math]::Round((Get-Percentile $lat 0.9), 0)
                MeanPredTokens = [Math]::Round((($runs | ForEach-Object { [double]$_.Result.PredN } | Measure-Object -Average).Average), 1)
                MeanWer = [Math]::Round((($scores | Measure-Object Wer -Average).Average), 3)
                MeanFullWer = [Math]::Round((($scores | Measure-Object FullWer -Average).Average), 3)
                ExactStrict = @($scores | Where-Object Strict).Count
                ExactWords = @($scores | Where-Object Lenient).Count
                ContentChanges = @($scores | Where-Object ContentChange).Count
                Answered = @($scores | Where-Object Answered).Count
                Refused = @($scores | Where-Object Refused).Count
                FillerFixtures = @($scores | Where-Object { $_.FillersLeft -gt 0 }).Count
                FillerTokens = [int](($scores | Measure-Object FillersLeft -Sum).Sum)
                ParseErrors = @($runs | Where-Object { $_.Result.ParseError }).Count
                ThinkingLeaks = @($runs | Where-Object { $_.Result.Reasoning -or $_.Result.Output -match '<think>' }).Count
                NonDeterministic = $nondet
                Fixtures = $Fixtures.Count
            }
            $summary += $row
            $row | Format-List | Out-String | Write-Host
            [pscustomobject]@{ summary = $row; prompt = $SystemPrompt; llama = $Llama.Tag; device = $devLine.Trim(); fixtures = $detail } |
                ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $ResultsDir "$($m.Id)-$mode.json")
        }
    }
    finally {
        if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
        Start-Sleep -Seconds 1
    }
}

Write-Host "`n=== summary ==="
$summary | Format-Table -AutoSize | Out-String -Width 250 | Write-Host
$summary | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $ResultsDir 'summary.json')
