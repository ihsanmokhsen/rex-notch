# Tes lalu build release ke folder dist\. Jalankan: .\build.ps1  (tanpa tes: -SkipTest)
param([switch]$SkipTest)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

# Di luar folder proyek karena gcc+LLD gagal pada path berspasi.
$target = "$env:USERPROFILE\.cargo\target-rex-notch"
$env:CARGO_TARGET_DIR = $target

# Hanya untuk toolchain GNU (tanpa Visual Studio). Butuh: rustup component add llvm-tools
# - dlltool bawaannya perlu assembler yang tidak disertakan; llvm-ar bisa menggantikan.
# - ld bawaannya salah menggabungkan tabel impor sehingga exe crash; pakai LLD.
if ((rustc -vV) -match 'host: .*windows-gnu$') {
    $bin = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin'
    $tools = "$target\tools"
    New-Item -ItemType Directory -Force $tools | Out-Null
    Copy-Item "$bin\llvm-ar.exe" "$tools\dlltool.exe"
    Copy-Item "$bin\rust-lld.exe" "$tools\ld.exe"
    Copy-Item "$bin\*.dll" $tools
    $env:Path = "$tools;$env:Path"
    $env:CARGO_ENCODED_RUSTFLAGS = "-Clink-arg=-B$tools"
}

cargo build --release
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$dll = Get-ChildItem $target\release\build -Recurse -Filter WebView2Loader.dll |
    Where-Object { $_.Directory.Name -eq 'x64' } |
    Sort-Object LastWriteTime | Select-Object -Last 1
# Hanya exe dan DLL yang ditimpa; dist\data (data pengguna) tidak disentuh.
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item $dll.FullName, $target\release\rex-notch.exe dist

if (-not $SkipTest) {
    $env:Path = "$PSScriptRoot\dist;$env:Path"
    cargo test
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if (Get-Command node -ErrorAction SilentlyContinue) {
        node --test tests/logic.test.js
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
}
Get-ChildItem dist -File | Select-Object Name, Length
