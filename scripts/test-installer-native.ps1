param([Parameter(Mandatory)][string]$Setup, [switch]$Collision, [switch]$RootDrive, [switch]$SkipPlayback)
$ErrorActionPreference = 'Stop'
$setupFile = (Resolve-Path $Setup).Path
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\BiliDeskNative'
if (Test-Path $key) { throw 'An installation already exists. Run this test in a clean profile.' }
$shellFolders = @([Environment]::GetFolderPath('DesktopDirectory'), [Environment]::GetFolderPath('Programs'))
$previous = @{}
foreach ($folder in $shellFolders) {
  foreach ($file in Get-ChildItem -LiteralPath $folder -Filter 'BiliDesk*.lnk') {
    $previous[$file.FullName] = (Get-FileHash -LiteralPath $file.FullName).Hash
  }
}
$index = 1
do {
  $name = if ($index -eq 1) { 'BiliDesk' } else { "BiliDesk ($index)" }
  $links = @($shellFolders | ForEach-Object { Join-Path $_ "$name.lnk" })
  $index++
} while ((Test-Path -LiteralPath $links[0]) -or (Test-Path -LiteralPath $links[1]))
$parent = Join-Path (Resolve-Path 'release').Path ("安装测试 " + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $parent | Out-Null
$guard = Join-Path $parent 'existing.txt'
Set-Content -LiteralPath $guard -Value 'keep'
if ($Collision) {
  $old = Join-Path $parent 'BiliDesk'
  New-Item -ItemType Directory -Path $old | Out-Null
  $oldFile = Join-Path $old 'BiliDesk.exe'
  Set-Content -LiteralPath $oldFile -Value 'keep'
}
$destination = $parent
if ($RootDrive) {
  $letter = 90..70 | ForEach-Object { ([char]$_).ToString() + ':' } | Where-Object { !([IO.Directory]::Exists($_ + '\')) -and !(Get-PSDrive $_[0].ToString() -ErrorAction SilentlyContinue) } | Select-Object -First 1
  if (!$letter) {throw 'No unused test drive letter'}
  subst.exe $letter $parent
  if ($LASTEXITCODE) {throw 'Cannot create temporary drive alias'}
  $destination = $letter + '\'
}
$leaf = if ($Collision) { 'BiliDesk (2)' } else { 'BiliDesk' }
$dir = [IO.Path]::Combine($destination, $leaf)
$exe = [IO.Path]::Combine($dir,'BiliDesk.exe')
$uninstall = [IO.Path]::Combine($dir,'Uninstall.exe')
try {
  $install = Start-Process $setupFile -ArgumentList "/S /D=$destination" -WindowStyle Hidden -PassThru -Wait
  if ($install.ExitCode) { throw "Installation failed: $($install.ExitCode)" }
  $entry = Get-ItemProperty -LiteralPath $key
  Write-Output "Selected $destination -> $($entry.InstallLocation)"
  if ($entry.DisplayName -ne 'BiliDesk' -or $entry.InstallLocation -ne $dir -or $entry.UninstallString -ne ('"' + $uninstall + '"')) { throw 'Wrong uninstall registration' }
  $shell = New-Object -ComObject Shell.Application
  foreach ($link in $links) {
    if (!(Test-Path -LiteralPath $link)) { throw "Missing shortcut: $link" }
    $shortcut = $shell.NameSpace((Split-Path $link)).ParseName((Split-Path $link -Leaf))
    $target = $shortcut.ExtendedProperty('System.Link.TargetParsingPath')
    if ($target -ne $exe) { throw "Incorrect shortcut: $link, target=$target, expected=$exe" }
  }
  $source = (Resolve-Path 'release/BiliDesk-win-x64').Path
  foreach ($file in Get-ChildItem $source -File -Recurse) {
    $dest = Join-Path $dir $file.FullName.Substring($source.Length + 1)
    if ((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) { throw "Bad file: $dest" }
  }
  Write-Output "Installed $($entry.DisplayVersion), files, shortcuts and uninstall entry verified"
  if (!$SkipPlayback) { & "$PSScriptRoot/memory-native.ps1" -Exe $exe }
  $upgrade = Start-Process $setupFile -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
  if ($upgrade.ExitCode -or (Get-ItemPropertyValue $key InstallLocation) -ne $dir) { throw 'Upgrade changed installation folder' }
  Write-Output 'Upgrade reused installation folder'
} finally {
  try {
  if ((Test-Path -LiteralPath $uninstall) -and (Get-ItemPropertyValue -LiteralPath $key -Name InstallLocation -ErrorAction SilentlyContinue) -eq $dir) {
    $remove = Start-Process $uninstall -ArgumentList '/S' -WindowStyle Hidden -PassThru -Wait
    if ($remove.ExitCode) { throw "Uninstall failed: $($remove.ExitCode)" }
    foreach ($item in @($key,$exe,$uninstall) + $links) {
      if (Test-Path -LiteralPath $item) { throw "Unexpected leftover: $item" }
    }
    Write-Output 'Uninstall verified'
  }
  } finally {
    if ($RootDrive) { subst.exe $letter /D }
  }
  foreach ($file in $previous.Keys) {
    if ((Get-FileHash -LiteralPath $file).Hash -ne $previous[$file]) { throw 'Existing shortcut changed' }
  }
  if ((Get-Content -LiteralPath $guard) -ne 'keep') { throw 'Parent file changed' }
  if ($Collision) {
    if ((Get-Content -LiteralPath $oldFile) -ne 'keep') { throw 'Existing app changed' }
    Remove-Item -LiteralPath $oldFile
    [IO.Directory]::Delete($old)
  }
  Remove-Item -LiteralPath $guard
  [IO.Directory]::Delete($parent)
  Write-Output 'Existing files and shortcuts preserved'
}
