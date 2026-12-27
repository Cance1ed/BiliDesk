param([string]$Exe='release/BiliDesk-win-x64/BiliDesk.exe', [string[]]$Modes=@('off','both','flow','vsr','portrait'))
$ErrorActionPreference='Stop'
$player=(Resolve-Path 'release/gpu-check/mpv.com').Path
foreach ($mode in $Modes) {
  $fixture=Join-Path (Resolve-Path release).Path "handoff-$mode.mp4"
  $pattern=if ($mode -eq 'portrait') {'720x1280:rate=24'} else {'1280x720:rate=30'}
  & $player --no-config --no-audio --ovc=libx264 "--o=$fixture" "av://lavfi:testsrc2=size=${pattern}:duration=2" | Out-Null
  if ($LASTEXITCODE -or !(Test-Path $fixture)) { throw 'Fixture generation failed' }
  $options=@('--memory-test',('"' + $fixture + '"'),'--test-autoplay','--test-offscreen','--test-handoff','--hidden')
  if ($mode -eq 'portrait') { $options+='--test-both' }
  elseif ($mode -ne 'off') { $options+="--test-$mode" }
  $app=Start-Process $Exe -ArgumentList $options -WindowStyle Hidden -PassThru
  if (!$app.WaitForExit(40000)) { $app.Kill(); throw "Timeout: $mode" }
  $folder=Get-Content (Join-Path $env:TEMP "bilidesk-probe-$($app.Id).txt") -Raw
  $result=Get-Content (Join-Path $folder 'memory.log') -Raw
  if ($app.ExitCode -or $result -ne 'two handoffs complete') { throw "Failed $mode - $result" }
  if ($mode -ne 'off') {
    $gpu=Get-Content (Join-Path $folder 'memory.gpu') -Raw
    $expected=if ($mode -eq 'portrait') {'both'} else {$mode}
    if ($gpu -notlike "gpu:$expected*") {throw "Unexpected GPU status: $gpu"}
  }
  Write-Output "$mode - $result"
}
