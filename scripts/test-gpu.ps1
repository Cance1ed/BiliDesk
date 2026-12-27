param([string]$Exe='release/BiliDesk-win-x64/BiliDesk.exe', [switch]$Offscreen)
$ErrorActionPreference = 'Stop'
$player = (Resolve-Path 'release/gpu-check/mpv.com').Path
foreach ($mode in 'both','vsr','flow','off','portrait','flow-res','cropped-4k') {
  $fixture = Join-Path (Resolve-Path release).Path "gpu-$mode.mp4"
  $pattern = if ($mode -eq 'portrait') {'720x1280:rate=24'} else {'1280x720:rate=30'}
  if ($mode -eq 'cropped-4k') { $pattern = '3840x2154:rate=30' }
  & $player --no-config --no-audio --ovc=libx264 "--o=$fixture" "av://lavfi:testsrc2=size=${pattern}:duration=5" | Out-Null
  if ($LASTEXITCODE -or !(Test-Path $fixture)) { throw 'Could not encode the synthetic sample' }
  $options = @('--memory-test',('"' + $fixture + '"'),'--test-autoplay','--test-both')
  if ($Offscreen) { $options += '--test-offscreen' }
  if ($mode -eq 'both') { $options += '--test-covered' }
  if ($mode -in 'flow','off') { $options += '--test-limit-res' }
  if ($mode -in 'vsr','off') { $options += '--test-limit-fps' }
  if ($mode -eq 'flow-res') { $options += '--test-limit-flow-res' }
  $p = Start-Process $Exe -ArgumentList $options -WindowStyle Hidden -PassThru
  if (!$p.WaitForExit(24000)) { $p.Kill(); throw "Timeout: $mode" }
  $dir = Get-Content (Join-Path $env:TEMP "bilidesk-probe-$($p.Id).txt") -Raw
  $state = Get-Content (Join-Path $dir 'memory.log') -Raw
  if ($mode -eq 'both' -and !(Test-Path (Join-Path $dir 'memory.retained'))) { throw 'Covered launch lost its first frame' }
  if ($p.ExitCode -or $state -ne 'gpu playing') { throw "No enhanced playback: $mode ($state)" }
  $info = Get-Content (Join-Path $dir 'memory.gpu') -Raw
  $expected = switch ($mode) {
    'portrait' { 'both' }
    'flow-res' { 'vsr' }
    'cropped-4k' { 'off' }
    default { $mode }
  }
  if ($info -notlike "gpu:$expected*") { throw "Expected $expected, got $info" }
  if ($expected -in 'flow','both') {
    $fps = $info.Split(':')
    if ([Math]::Abs([double]$fps[-1] / [double]$fps[-2] - 2) -gt 0.05) { throw "Not 2x: $info" }
  }
  Write-Output "Playback confirmed ($mode): $info"
}
