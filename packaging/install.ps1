# Islet installer: copies islet.exe next to this script into %LOCALAPPDATA%\Programs\Islet,
# adds a Start Menu shortcut and (optionally) autostart. Run: powershell -ExecutionPolicy Bypass -File install.ps1 [-Autostart] [-Uninstall]
param([switch]$Autostart, [switch]$Uninstall)
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Islet'
$lnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Islet.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
Get-Process islet -ErrorAction SilentlyContinue | Stop-Process -Force
if ($Uninstall) {
    Remove-Item $lnk -Force -ErrorAction SilentlyContinue
    Remove-ItemProperty $run -Name Islet -ErrorAction SilentlyContinue
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host 'Islet removed (settings in %LOCALAPPDATA%\Islet were kept).'
    return
}
$src = Join-Path $PSScriptRoot 'islet.exe'
if (-not (Test-Path $src)) { throw "islet.exe not found next to install.ps1" }
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $src (Join-Path $dir 'islet.exe') -Force
$sh = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$sh.TargetPath = Join-Path $dir 'islet.exe'; $sh.WorkingDirectory = $dir; $sh.Save()
if ($Autostart) { Set-ItemProperty $run -Name Islet -Value ('"' + (Join-Path $dir 'islet.exe') + '"') }
Start-Process (Join-Path $dir 'islet.exe')
Write-Host "Islet installed to $dir"
