# Build release into .\app ; with -Installer also makes dist\HanamyWeb-Setup.exe
param([switch]$Installer)
$ErrorActionPreference = 'Stop'
$llvm = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\MartinStorsjo*\llvm*\bin\x86_64-w64-mingw32-clang.exe" | Select-Object -Last 1
$env:PATH = "$env:USERPROFILE\.cargo\bin;$($llvm.DirectoryName);$env:PATH"
Set-Location $PSScriptRoot
# Keep local paths (and the user name in them) out of the exe
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$PSScriptRoot=."
$ErrorActionPreference = 'Continue'
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force app | Out-Null
Copy-Item target\release\HanamyWeb.exe app\ -Force
Get-ChildItem target\release\build -Recurse -Filter WebView2Loader.dll | Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1 | Copy-Item -Destination app\ -Force
Copy-Item scene app\ -Recurse -Force
if ($Installer) {
  & "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /Qp installer.iss
  if ($LASTEXITCODE -ne 0) { exit 1 }
}
