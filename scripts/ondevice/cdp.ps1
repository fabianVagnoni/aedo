# Minimal Chrome DevTools Protocol client for the overlay webview.
# The app must be started with
#   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
# Dot-source, then: Invoke-OverlayJs 'document.title'
$script:CdpPort = 9333

function Get-OverlayWsUrl {
    $targets = Invoke-RestMethod -UseBasicParsing "http://127.0.0.1:$script:CdpPort/json"
    ($targets | Where-Object { $_.url -like '*overlay*' } | Select-Object -First 1).webSocketDebuggerUrl
}

function Invoke-Cdp([string]$Method, [hashtable]$Params = @{}) {
    $ws = New-Object System.Net.WebSockets.ClientWebSocket
    $ws.Options.KeepAliveInterval = [TimeSpan]::Zero
    $ws.ConnectAsync([Uri](Get-OverlayWsUrl), [Threading.CancellationToken]::None).Wait()
    try {
        $msg = @{ id = 1; method = $Method; params = $Params } | ConvertTo-Json -Depth 10 -Compress
        $bytes = [Text.Encoding]::UTF8.GetBytes($msg)
        $ws.SendAsync([ArraySegment[byte]]$bytes, 'Text', $true, [Threading.CancellationToken]::None).Wait()
        $buf = New-Object byte[] (1MB)
        $sb = New-Object Text.StringBuilder
        while ($true) {
            $sb.Clear() | Out-Null
            do {
                $r = $ws.ReceiveAsync([ArraySegment[byte]]$buf, [Threading.CancellationToken]::None).Result
                $sb.Append([Text.Encoding]::UTF8.GetString($buf, 0, $r.Count)) | Out-Null
            } while (-not $r.EndOfMessage)
            $resp = $sb.ToString() | ConvertFrom-Json
            if ($resp.id -eq 1) { return $resp }
        }
    } finally {
        $ws.Dispose()
    }
}

function Invoke-OverlayJs([string]$Expr) {
    $r = Invoke-Cdp 'Runtime.evaluate' @{ expression = $Expr; returnByValue = $true }
    $r.result.result.value
}

# Records every visible-text change of the overlay page with a wall-clock
# timestamp into window.__lv (cleared by this call).
function Start-OverlayRecorder {
    Invoke-OverlayJs @'
(() => {
  window.__lv = [];
  if (window.__lvObs) window.__lvObs.disconnect();
  const snap = () => {
    const c = document.querySelector('.stext-cap .committed');
    const d = document.querySelector('.stext-cap .tentative');
    return { t: Date.now(), text: document.body.innerText,
             committed: c ? c.textContent : null, tentative: d ? d.textContent : null };
  };
  let last = '';
  window.__lvObs = new MutationObserver(() => {
    const s = snap();
    if (s.text !== last) { last = s.text; window.__lv.push(s); }
  });
  window.__lvObs.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
  return 'ok';
})()
'@
}

function Get-OverlayRecord { Invoke-OverlayJs 'JSON.stringify(window.__lv || [])' | ConvertFrom-Json }

function Save-OverlayScreenshot([string]$Path) {
    $r = Invoke-Cdp 'Page.captureScreenshot' @{ format = 'png' }
    [IO.File]::WriteAllBytes($Path, [Convert]::FromBase64String($r.result.data))
}
