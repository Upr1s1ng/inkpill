# Inkpill installer: copies inkpill.exe next to this script into %LOCALAPPDATA%\Programs\Inkpill,
# adds a Start Menu shortcut and (optionally) autostart. Run: powershell -ExecutionPolicy Bypass -File install.ps1 [-Autostart] [-Uninstall]
param([switch]$Autostart, [switch]$Uninstall)
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Inkpill'
$lnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Inkpill.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
Get-Process inkpill -ErrorAction SilentlyContinue | Stop-Process -Force
# Clear away an install made under an earlier name (its settings are carried over by the app).
foreach ($old in 'Islet', 'Notch') {
    $oldDir = Join-Path $env:LOCALAPPDATA "Programs\$old"
    Get-Process $old -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$oldDir\*" } | Stop-Process -Force
    if (Test-Path "$oldDir\$old.exe") {
        if (-not $Uninstall -and (Get-ItemProperty $run -Name $old -ErrorAction SilentlyContinue)) { $Autostart = $true }
        Remove-ItemProperty $run -Name $old -ErrorAction SilentlyContinue
        Remove-Item "$oldDir\$old.exe", ($lnk -replace 'Inkpill\.lnk$', "$old.lnk") -Force -ErrorAction SilentlyContinue
        if (-not (Get-ChildItem $oldDir -Force)) { Remove-Item $oldDir -Force }
    }
}
if ($Uninstall) {
    Remove-Item $lnk -Force -ErrorAction SilentlyContinue
    Remove-ItemProperty $run -Name Inkpill -ErrorAction SilentlyContinue
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host 'Inkpill removed (settings in %LOCALAPPDATA%\Inkpill were kept).'
    return
}
$src = Join-Path $PSScriptRoot 'inkpill.exe'
if (-not (Test-Path $src)) { throw "inkpill.exe not found next to install.ps1" }
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item $src (Join-Path $dir 'inkpill.exe') -Force
$sh = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$sh.TargetPath = Join-Path $dir 'inkpill.exe'; $sh.WorkingDirectory = $dir; $sh.Save()
if ($Autostart) { Set-ItemProperty $run -Name Inkpill -Value ('"' + (Join-Path $dir 'inkpill.exe') + '"') }
Start-Process (Join-Path $dir 'inkpill.exe')
Write-Host "Inkpill installed to $dir"
