<#
.SYNOPSIS
  Builds HasaraMd.

.DESCRIPTION
  Uses the Rust GNU toolchain (no Visual Studio needed). Rust's bundled MinGW
  dlltool cannot run without an assembler, so a small pure-Rust replacement
  (tools/dlltool-shim) is built first and handed to rustc via -C dlltool.

.EXAMPLE
  ./build.ps1            # release build -> dist\HasaraMd.exe
  ./build.ps1 -Debug     # debug build
  ./build.ps1 -Test      # run the unit tests
  ./build.ps1 -Installer # release build + dist\HasaraMd-<version>-setup.exe
#>
param(
  [switch]$Debug,
  [switch]$Test,
  [switch]$Installer
)
# Native tools (cargo) write progress to stderr; failures are caught via $LASTEXITCODE.
$ErrorActionPreference = 'Continue'
$root = $PSScriptRoot
$toolchain = 'stable-x86_64-pc-windows-gnu'

if (-not (rustup toolchain list | Select-String -SimpleMatch $toolchain)) {
  Write-Host "Installing Rust toolchain $toolchain ..." -ForegroundColor Cyan
  rustup toolchain install $toolchain --profile minimal
}

$shimDir = Join-Path $root 'tools\dlltool-shim'
$shim = Join-Path $shimDir 'target\release\dlltool-shim.exe'
if (-not (Test-Path $shim)) {
  Write-Host 'Building dlltool shim ...' -ForegroundColor Cyan
  cargo "+$toolchain" build --release --manifest-path (Join-Path $shimDir 'Cargo.toml')
  if ($LASTEXITCODE) { throw 'dlltool shim build failed' }
}
# Besides the shim: keep this PC's folder and user names out of the binary.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustSrc = Join-Path (rustc "+$toolchain" --print sysroot) 'lib\rustlib\src\rust'
$flags = '-C', "dlltool=$shim", "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustSrc=rust", "--remap-path-prefix=$root=src"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f

# The GNU build links WebView2 through Microsoft's WebView2Loader.dll, which
# must sit next to the executable (webview2-com-sys ships a signed copy).
function Get-WebView2Loader([string]$profile) {
  Get-ChildItem (Join-Path $root "target\$profile\build") -Recurse -Filter WebView2Loader.dll -ErrorAction SilentlyContinue |
    Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1 -ExpandProperty FullName
}

Push-Location $root
try {
  if ($Test) {
    cargo "+$toolchain" test --no-run
    if ($LASTEXITCODE) { throw 'test build failed' }
    $loader = Get-WebView2Loader 'debug'
    Get-ChildItem (Join-Path $root 'target\debug') -Recurse -Filter 'HasaraMd-*.exe' | ForEach-Object { Copy-Item $loader $_.DirectoryName -Force }
    cargo "+$toolchain" test
    if ($LASTEXITCODE) { throw 'tests failed' }
    return
  }
  if ($Debug) {
    cargo "+$toolchain" build
  } else {
    cargo "+$toolchain" build --release
  }
  if ($LASTEXITCODE) { throw 'build failed' }
  $profileDir = if ($Debug) { 'debug' } else { 'release' }
  Copy-Item (Get-WebView2Loader $profileDir) (Join-Path $root "target\$profileDir") -Force
  if (-not $Debug) {
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force $dist | Out-Null
    Copy-Item (Join-Path $root 'target\release\HasaraMd.exe') $dist -Force
    Copy-Item (Join-Path $root 'target\release\WebView2Loader.dll') $dist -Force
    Copy-Item (Join-Path $root 'assets\HasaraMd.ico') $dist -Force
    Write-Host "Built $dist\HasaraMd.exe" -ForegroundColor Green
    if ($Installer) {
      node (Join-Path $root 'tools\installer\notices.mjs')
      if ($LASTEXITCODE) { throw 'collecting licences failed' }
      $tool = Join-Path $root 'tools\installer'
      $iscc = Join-Path $tool 'node_modules\innosetup\bin\ISCC.exe'
      if (-not (Test-Path $iscc)) { npm install --prefix $tool --no-fund --no-audit }
      $version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
      & $iscc /Qp "/DAppVersion=$version" (Join-Path $tool 'setup.iss')
      if ($LASTEXITCODE) { throw 'installer build failed' }
      Write-Host "Built $dist\HasaraMd-$version-setup.exe" -ForegroundColor Green
    }
  }
} finally {
  Pop-Location
}
