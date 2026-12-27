param([string]$Exe='release/BiliDesk-win-x64/BiliDesk.exe')
$ErrorActionPreference='Stop'
$exePath=(Resolve-Path $Exe).Path
$fixture=Join-Path (Resolve-Path release).Path 'stall-faststart.mp4'
& ./release/BiliDesk-win-x64/mpv/ffmpeg.exe -v error -nostdin -y -stream_loop 2 -i release/gpu-both.mp4 -c copy -movflags +faststart $fixture
if ($LASTEXITCODE) { throw 'Failed to generate fixture' }
$clip=[IO.File]::ReadAllBytes($fixture)
$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$listener.Start()
$url="http://127.0.0.1:$($listener.LocalEndpoint.Port)/test.mp4"
$clients=@()
function Get-TestPlayer {
  Get-CimInstance Win32_Process -Filter "Name='mpv.exe' AND ParentProcessId=$($app.Id)" |
    Where-Object ExecutablePath -eq (Join-Path (Split-Path $exePath) 'mpv\mpv.exe')
}
function Invoke-TestPlayerCommand($player,$command) {
  if ($player.ParentProcessId -ne $app.Id -or $player.CommandLine -notmatch '--input-ipc-server=\\\\\.\\pipe\\(bilidesk-[a-f0-9-]+)') {throw 'Missing test player IPC'}
  $pipe=[IO.Pipes.NamedPipeClientStream]::new('.', $Matches[1], 'InOut', 'Asynchronous')
  try {
    $pipe.Connect(1000)
    $wr=[IO.StreamWriter]::new($pipe,[Text.UTF8Encoding]::new($false))
    $rd=[IO.StreamReader]::new($pipe)
    $wr.WriteLine((@{command=$command;request_id=111}|ConvertTo-Json -Compress))
    $wr.Flush()
    do {
      $line=$rd.ReadLineAsync()
      if(!$line.Wait(1500) -or !$line.Result){throw 'IPC timeout'}
      $reply=$line.Result|ConvertFrom-Json
    } while ($reply.request_id -ne 111)
    if ($reply.error -ne 'success'){throw $reply.error}
    $reply.data
  } finally {$pipe.Dispose()}
}
try {
  $argsTest=@('--memory-test',('"' + $fixture + '"'),'--test-autoplay','--test-offscreen','--test-handoff','--hidden')
  $app=Start-Process $exePath -ArgumentList $argsTest -WindowStyle Hidden -PassThru
  Start-Sleep -Milliseconds 1500
  $old=Get-TestPlayer
  if (!$old -or $app.HasExited) {throw 'Test player did not start'}
  $null=Invoke-TestPlayerCommand $old @('loadfile',$url,'replace')
  $watch=[Diagnostics.Stopwatch]::StartNew()
  $stuck=$null
  $done=$false
  while ($watch.Elapsed.TotalSeconds -lt 23 -and !$app.HasExited) {
    if ($listener.Pending()) {
      $client=$listener.AcceptTcpClient()
      $clients+=$client
      $stream=$client.GetStream()
      $stream.ReadTimeout=1500
      $reader=[IO.StreamReader]::new($stream)
      while ($reader.ReadLine()) {}
      $header=[Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: video/mp4`r`nContent-Length: $($clip.Length)`r`n`r`n")
      $stream.Write($header,0,$header.Length)
      # Deliberately leave the connection open but never send the rest.
      $stream.Write($clip,0,[int]($clip.Length/3))
    }
    $players=@(Get-TestPlayer)
    $new=$players | Where-Object ProcessId -ne $old.ProcessId | Select-Object -First 1
    if ($new) {
      if (!$stuck -or $new.CommandLine -notmatch '--start=([0-9.]+)') {throw "No resume offset, stalled=$stuck requests=$($clients.Count) elapsed=$($watch.Elapsed.TotalSeconds)"}
      $offset=[double]$Matches[1]
      if ([math]::Abs($offset-$stuck) -gt 1.1) {throw "Bad resume point $offset vs $stuck"}
      Start-Sleep -Milliseconds 1700
      $pos=Invoke-TestPlayerCommand $new @('get_property','time-pos')
      if ($pos -lt $offset+0.5 -or @(Get-TestPlayer).Count -ne 1) {throw 'Recovery failed'}
      Write-Output "Buffer stalled at $stuck s, reopened at $offset s, advanced to $pos s. One player."
      $done=$true
      break
    }
    if (!$stuck -and $clients.Count -and (Invoke-TestPlayerCommand $old @('get_property','paused-for-cache'))) {
      $stuck=Invoke-TestPlayerCommand $old @('get_property','time-pos')
      if ($stuck -lt 1) { $stuck=$null }
    }
    Start-Sleep -Milliseconds 180
  }
  if (!$done){throw "Stall test timeout, recorded $stuck"}
} finally {
  if ($app -and !$app.HasExited) {$app.Kill();$app.WaitForExit()}
  foreach ($client in $clients) {$client.Dispose()}
  $listener.Stop()
}
