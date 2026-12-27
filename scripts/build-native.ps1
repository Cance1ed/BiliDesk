param([string]$SevenZip = '', [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
function Get-BiliDeskDigest([string]$Path) {
  $sha = [Security.Cryptography.SHA256]::Create()
  $file = [IO.File]::OpenRead((Resolve-Path $Path).Path)
  try { [BitConverter]::ToString($sha.ComputeHash($file)).Replace('-', '') }
  finally { $file.Dispose(); $sha.Dispose() }
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
  if (!$SkipBuild) {
    npm.cmd run build
    if ($LASTEXITCODE) { throw 'UI build failed' }
    # Keep local account and checkout paths out of panic locations in public builds.
    $previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
    try {
      $flags = @()
      if ($previousFlags) { $flags += $previousFlags }
      elseif ($env:RUSTFLAGS) { $flags += ($env:RUSTFLAGS -split ' ' | Where-Object { $_ }) }
      $flags += "--remap-path-prefix=$($env:USERPROFILE)=/home/builder"
      $flags += "--remap-path-prefix=$($PWD.Path)=/src/BiliDesk"
      $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
      cargo build --manifest-path native/Cargo.toml --release --locked
      if ($LASTEXITCODE) { throw 'Rust build failed' }
    } finally { $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags }
  }
  $dir = 'release/BiliDesk-win-x64'
  New-Item -ItemType Directory -Path "$dir/mpv" -Force | Out-Null
  $archive = 'release/mpv-af4a2cd749.7z'
  $uri = 'https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-25-af4a2cd749/mpv-x86_64-20261225-git-af4a2cd749.7z'
  if (!(Test-Path $archive)) { Invoke-WebRequest -Uri $uri -OutFile $archive }
  if ((Get-BiliDeskDigest $archive) -ne '2D89A9D53A96156C6C9F9653073260BD20355E55A28D743C1A715AEBCB7BCA56') { throw 'Unexpected mpv archive SHA256' }
  $ffArchive = 'release/ffmpeg-efe92f047.7z'
  if (!(Test-Path $ffArchive)) { Invoke-WebRequest -Uri 'https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-25-af4a2cd749/ffmpeg-lgpl-x86_64-git-efe92f047.7z' -OutFile $ffArchive }
  if ((Get-BiliDeskDigest $ffArchive) -ne '3FC3EA2644B4384F55CBE1CBD492A9FA218790724D261C3FA983086D1BF253B6') { throw 'Unexpected FFmpeg archive SHA256' }
  if (!$SevenZip) {
    $SevenZip = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
    if (!$SevenZip) {
      $cache = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'electron-builder/Cache'
      $SevenZip = Get-ChildItem $cache -Filter 7za.exe -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
    }
  }
  if (!$SevenZip) { throw 'Install 7-Zip or specify -SevenZip C:\path\to\7z.exe' }
  & $SevenZip x $archive "-o$dir/mpv" mpv.exe -y
  if ($LASTEXITCODE) { throw 'mpv extraction failed' }
  & $SevenZip x $ffArchive "-o$dir/mpv" ffmpeg.exe -y
  if ($LASTEXITCODE) { throw 'FFmpeg extraction failed' }
  & $SevenZip x $archive "-orelease/gpu-check" mpv.exe mpv.com -y
  if ($LASTEXITCODE) { throw 'mpv extraction failed' }
  $oldCompiler = Join-Path $dir 'mpv/d3dcompiler_43.dll'
  if (Test-Path -LiteralPath $oldCompiler) { Remove-Item -LiteralPath $oldCompiler }
  Copy-Item native/target/release/bilidesk-native.exe "$dir/BiliDesk.exe"
  Copy-Item native/wallpaper.lua,native/tile.glsl,LICENSE,NOTICE,docs/native.md $dir
  node scripts/native-notices.mjs
  if ($LASTEXITCODE) { throw 'Native third-party notices failed' }
  $files = @('BiliDesk.exe','wallpaper.lua','tile.glsl','mpv/mpv.exe','mpv/ffmpeg.exe','LICENSE','NOTICE','THIRD_PARTY_NOTICES.txt','native.md')
  $zip = "$dir.zip"
  $inputs = $files | ForEach-Object { Join-Path $dir $_ }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  Add-Type -AssemblyName System.IO.Compression
  $stream = [IO.File]::Open((Join-Path $PWD.Path $zip),[IO.FileMode]::Create)
  try {
    $package = [IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
    try {
      for ($i=0; $i -lt $files.Count; $i++) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($package,(Resolve-Path $inputs[$i]).Path,$files[$i]) | Out-Null
      }
    } finally { $package.Dispose() }
  } finally { $stream.Dispose() }
  Get-BiliDeskDigest $zip
} finally { Pop-Location }
