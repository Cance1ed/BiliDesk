param([string]$Fixture = 'tests/fixtures/landscape.webm', [string]$Exe='release/BiliDesk-win-x64/BiliDesk.exe', [switch]$Autoplay, [switch]$Offscreen)
$ErrorActionPreference = 'Stop'
$options = @('--memory-test', ('"' + (Resolve-Path $Fixture).Path + '"'))
if ($Autoplay) { $options += '--test-autoplay' }
if ($Offscreen) { $options += '--test-offscreen' }
$profileDir = Join-Path (Resolve-Path release).Path 'memory-webview'
$oldProfile = $env:WEBVIEW2_USER_DATA_FOLDER
try {
  $env:WEBVIEW2_USER_DATA_FOLDER = $profileDir
  $p = Start-Process -FilePath $Exe -ArgumentList $options -WindowStyle Hidden -PassThru
} finally {
  $env:WEBVIEW2_USER_DATA_FOLDER = $oldProfile
}
$marker = Join-Path $env:TEMP "bilidesk-probe-$($p.Id).txt"
$history = [Collections.Generic.Queue[object]]::new()
$step=0
$passed=$true
while (!$p.HasExited) {
  if ($p.StartTime -lt (Get-Date).AddSeconds(-80)) { $p.Kill(); throw 'Smoke timeout' }
  $all = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,WorkingSetSize,Name -Filter "Name='BiliDesk.exe' OR Name='mpv.exe' OR Name='ffmpeg.exe' OR Name='msedgewebview2.exe' OR Name='bilidesk-native.exe'")
  $ids = @($p.Id)
  do {
    $more = @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)
    $ids += $more
  } while ($more.Count)
  $tree = @($all | Where-Object { $_.ProcessId -in $ids })
  $history.Enqueue([pscustomobject]@{count=$tree.Count; MiB=[Math]::Round(($tree | Measure-Object WorkingSetSize -Sum).Sum/1MB); players=@($tree | Where-Object { $_.Name -in 'mpv.exe','ffmpeg.exe' }).Count; views=@($tree | Where-Object Name -eq 'msedgewebview2.exe').Count})
  if ($history.Count -gt 3) { $null=$history.Dequeue() }
  if (Test-Path $marker) {
    $folder = Get-Content $marker -Raw
    $log = Join-Path $folder 'memory.log'
    if (Test-Path $log) {
      $lines = @(Get-Content $log)
      while ($step -lt $lines.Count) {
        $line=$lines[$step++]
        $sample = $history.Peek()
        Write-Output "$line $sample"
        if ($line -match 'error|loading' -or ($line -match '^(playing|switch|switched|resumed) ' -and $line -notmatch ' playing$') -or ($line -match '^paused ' -and $line -ne 'paused paused')) {$passed=$false}
        if ($line -match '^(locked|stopped|done) ' -and ($sample.players -or $sample.views)) {$passed=$false}
        if ($line -match '^(tray|switched|paused|resumed|unlocked) ' -and ($sample.players -ne 1 -or $sample.views)) {$passed=$false}
        if ($line -match '^locked ' -and $line -ne 'locked paused') {$passed=$false}
        if ($line -match '^unlocked ' -and $line -ne 'unlocked playing') {$passed=$false}
      }
    }
  }
  Start-Sleep -Milliseconds 125
}
if ($step -lt 16 -or !$passed -or $p.ExitCode -ne 0) { throw "Failed: $step stages, exit $($p.ExitCode), log $log" }
