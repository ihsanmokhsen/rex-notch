# Pasang Rex Notch untuk pengguna ini. Jalankan setelah .\build.ps1. Data lama tidak dihapus.
$ErrorActionPreference = 'Stop'
$dest = "$env:LOCALAPPDATA\Programs\RexNotch"
Get-Process rex-notch -ErrorAction SilentlyContinue |
    Where-Object Path -eq "$dest\rex-notch.exe" | Stop-Process
Start-Sleep -Milliseconds 800
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item "$PSScriptRoot\dist\rex-notch.exe", "$PSScriptRoot\dist\WebView2Loader.dll" $dest -Force

$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Rex Notch.lnk"
$s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
$s.TargetPath = "$dest\rex-notch.exe"
$s.WorkingDirectory = $dest
$s.Save()

# Lewat Explorer agar tidak ikut mati bersama terminal ini.
explorer.exe $link
Start-Sleep 3
Get-Process rex-notch -ErrorAction SilentlyContinue | Select-Object Id, Path
