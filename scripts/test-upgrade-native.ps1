param([switch]$LegacyOnly)
$ErrorActionPreference='Stop'
$test = 'HKCU:\Software\BiliDeskUpgradeTest'
$native = "$test\Native"
$legacy = 'HKCU:\Software\BiliDeskUpgradeTestLegacy'
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\BiliDeskUpgradeTestLegacy'
foreach ($key in @($test,$legacy,$uninstall)) { if (Test-Path $key) { throw "Test keys already exist: $key" } }
$root=Join-Path (Resolve-Path release).Path ("upgrade-test-"+[guid]::NewGuid().ToString('N'))
$old=Join-Path $root 'BiliDesk'
$new=Join-Path $root 'BiliDesk (2)'
$setup=(Resolve-Path 'release/test-upgrade.exe').Path
try {
  New-Item -ItemType Directory -Path "$old\resources","$old\test-desktop","$old\test-menu" | Out-Null
  foreach ($name in 'BiliDesk.exe','Uninstall BiliDesk.exe','icudtl.dat','resources\app.asar','keep.txt','resources\keep.txt') {
    Set-Content -LiteralPath (Join-Path $old $name) -Value 'fixture'
  }
  New-Item -Path $legacy,$uninstall,"$test\Run" -Force | Out-Null
  Set-ItemProperty $legacy InstallLocation $old
  Set-ItemProperty $uninstall UninstallString ('"'+$old+'\Uninstall BiliDesk.exe" /currentuser')
  Set-ItemProperty "$test\Run" 'electron.app.BiliDesk' ('"'+$old+'\BiliDesk.exe" --hidden')
  if (!$LegacyOnly) {
    New-Item -Path $native -Force | Out-Null
    Set-ItemProperty $native InstallLocation $new
    New-ItemProperty $native -Name LinkIndex -Value 2 -PropertyType DWord | Out-Null
    New-Item -ItemType Directory -Path "$new\mpv" | Out-Null
    foreach ($name in 'BiliDesk.exe','Uninstall.exe','wallpaper.lua','mpv\mpv.exe') {
      Set-Content -LiteralPath (Join-Path $new $name) -Value 'fixture'
    }
    Set-Content -LiteralPath "$old\test-desktop\BiliDesk (2).lnk" -Value 'test shortcut'
  }
  foreach ($pass in 1,2) {
    $p=Start-Process $setup -ArgumentList '/S',"/D=$root" -PassThru -Wait -WindowStyle Hidden
    if ($p.ExitCode -ne 0) { throw "Installer failed $($p.ExitCode)" }
    if ((Get-ItemPropertyValue $native InstallLocation) -ne $old) { throw 'Wrong upgrade directory' }
    if ((Get-FileHash "$old\BiliDesk.exe").Hash -ne (Get-FileHash 'release/BiliDesk-win-x64/BiliDesk.exe').Hash) {throw 'Binary mismatch'}
    foreach($item in @($new,$legacy,$uninstall,"$old\resources\app.asar","$old\test-desktop\BiliDesk (2).lnk")) {
      if(Test-Path -LiteralPath $item){throw "Unexpected leftover: $item"}
    }
    foreach ($file in 'test-desktop\BiliDesk.lnk','test-menu\BiliDesk.lnk','Uninstall.exe','mpv\mpv.exe') {
      if (!(Test-Path -LiteralPath (Join-Path $old $file))) {throw "Missing $file"}
    }
    if ((Get-ItemProperty "$test\Run").'electron.app.BiliDesk') {throw 'Obsolete startup entry'}
    Write-Output "Upgrade $pass verified (legacy only: $LegacyOnly)"
  }
  $p=Start-Process "$old\Uninstall.exe" -ArgumentList '/S' -PassThru -Wait -WindowStyle Hidden
  if ($p.ExitCode -ne 0 -or (Test-Path $native)) {throw 'Test uninstall failed'}
  foreach ($name in 'keep.txt','resources\keep.txt') {
    $f=Join-Path $old $name
    if ((Get-Content -LiteralPath $f) -ne 'fixture') {throw 'Unrelated file changed'}
    Remove-Item -LiteralPath $f
  }
  foreach ($d in @("$old\resources",$old,$root)) { [IO.Directory]::Delete($d) }
  Write-Output 'Uninstall preserved unrelated files'
} finally {
  foreach ($key in @($uninstall,$legacy,$native,"$test\Run",$test)) {
    if (Test-Path -LiteralPath $key) {Remove-Item -LiteralPath $key}
  }
}
