param([string]$Exe='release/BiliDesk-win-x64/BiliDesk.exe',[string]$Fixture='release/gpu-both.mp4',[string[]]$Modes=@('off','vsr','flow','both'),[int]$Runs=2)
$ErrorActionPreference='Stop'
$fixturePath=(Resolve-Path -LiteralPath $Fixture).Path
$profilePath = Join-Path (Resolve-Path release).Path 'profile-webview'
foreach($run in 1..$Runs) {
  foreach($mode in $Modes) {
    $options=@('--memory-test',('"' + $fixturePath + '"'),'--test-autoplay')
    if($mode -ne 'off') { $options+="--test-$mode" }
    $p=Start-Process -FilePath $Exe -ArgumentList $options -WindowStyle Hidden -PassThru -Environment @{ WEBVIEW2_USER_DATA_FOLDER=$profilePath }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $samples=@()
    $marker=Join-Path $env:TEMP "bilidesk-probe-$($p.Id).txt"
    while (!$p.HasExited) {
      if($watch.Elapsed.TotalSeconds -gt 65){$p.Kill();throw 'Timeout'}
      $all=@(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,WorkingSetSize,PrivatePageCount,KernelModeTime,UserModeTime,Name -Filter "Name='BiliDesk.exe' OR Name='mpv.exe' OR Name='ffmpeg.exe' OR Name='msedgewebview2.exe'")
      $ids=@($p.Id)
      do {
        $more=@($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)
        $ids+=$more
      } while($more.Count)
      $tree=@($all | Where-Object {$_.ProcessId -in $ids})
      $rows=@{}
      foreach($row in $tree) {
        $key=$row.Name
        if(!$rows.ContainsKey($key)) {$rows[$key]=@{ws=0;cpu=0;private=0;ids=@()}}
        $rows[$key].ws+=$row.WorkingSetSize/1MB
        $rows[$key].private+=$row.PrivatePageCount/1MB
        $rows[$key].ids+=$row.ProcessId
        $rows[$key].cpu+=([double]$row.KernelModeTime+[double]$row.UserModeTime)/1e7
      }
      $samples+=[pscustomobject]@{t=$watch.Elapsed.TotalSeconds;data=$rows}
      Start-Sleep -Milliseconds 130
    }
    $dir=Get-Content $marker -Raw
    $state=Get-Content (Join-Path $dir 'memory.log') -Raw
    if($p.ExitCode -or $state -match 'error|failed|loading') {throw "Invalid run $state"}
    if($mode -ne 'off') {
      $gpu=Get-Content (Join-Path $dir 'memory.gpu') -Raw
      if ($gpu -notlike "gpu:$mode*"){throw "Incorrect filter: $gpu"}
    }
    # Let the WebView2 browser exit before reusing its isolated profile.
    $window=@($samples | Where-Object {$_.data.ContainsKey('mpv.exe') -and $_.data.ContainsKey('msedgewebview2.exe') -and $_.t -lt 4.5} | Select-Object -Last 4)
    foreach ($id in $ids) {
      $view=Get-Process -Id $id -ErrorAction SilentlyContinue
      if ($view -and $view.ProcessName -eq 'msedgewebview2') { $null=$view.WaitForExit(1200) }
    }
    if($window.Count -lt 2) {throw 'Insufficient samples'}
    $summary=foreach($key in 'BiliDesk.exe','mpv.exe','ffmpeg.exe','msedgewebview2.exe') {
      $ws=($window | ForEach-Object { $_.data[$key].ws } | Measure-Object -Average).Average
      $mem=($window | ForEach-Object { $_.data[$key].private } | Measure-Object -Average).Average
      $cpu=($window[-1].data[$key].cpu-$window[0].data[$key].cpu)/($window[-1].t-$window[0].t)
      $cores=if (($window[0].data[$key].ids -join ',') -eq ($window[-1].data[$key].ids -join ',')) {[math]::Round($cpu,2)} else {'n/a'}
      if ($ws) { "$key WS=$([math]::Round($ws)) private=$([math]::Round($mem)) cores=$cores" }
    }
    Write-Output "Run $run $mode $($summary -join ' | ')"
    if($mode -eq 'off') {
      foreach($time in 4,21,26) {
        $sample=$samples | Where-Object t -gt $time | Select-Object -First 1
        if($sample){Write-Output "t=$time $($sample.data.Keys -join ',') WS=$([math]::Round(($sample.data.Values.ws | Measure-Object -Sum).Sum))"}
      }
    }
  }
}
