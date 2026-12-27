param([string]$Makensis = '')
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
  if (!$Makensis) {
    $Makensis = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
    if (!$Makensis) {
      $cache = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'electron-builder/Cache'
      $Makensis = Get-ChildItem $cache -Filter makensis.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.DirectoryName 'Include/MUI2.nsh') } |
        Select-Object -First 1 -ExpandProperty FullName
    }
  }
  if (!$Makensis) { throw 'Install NSIS 3 or pass -Makensis with the path to makensis.exe' }
  $manifest = Get-Content native/Cargo.toml -Raw
  if ($manifest -notmatch '(?m)^version\s*=\s*"((\d+\.\d+\.\d+)(?:-[a-z]+\.\d+)?)"') { throw 'Invalid Rust version' }
  $version = $Matches[1]
  $numeric = $Matches[2] + '.0'
  & $Makensis /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DNUMVERSION=$numeric" native/installer.nsi
  if ($LASTEXITCODE) { throw 'Installer compilation failed' }
  Get-Item "release/BiliDesk-$version-win-x64-Setup.exe" | Select-Object FullName,Length
} finally { Pop-Location }
