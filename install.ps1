# Install Watchy for the current user (Windows PowerShell 5.1 or later). Build first: cargo build --release
#
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Dir <folder>] [-Portable] [-Autostart] [-DesktopShortcut] [-NoStart]
#
# Copies target\release\watchy.exe, watchy-watcher.exe and assets\icon.ico into -Dir (default
# %LOCALAPPDATA%\Programs\Watchy). -Portable: the data folder is <Dir>\data instead of %APPDATA%\Watchy.
# An unchanged exe (same hash) is skipped. A changed watcher is stopped (only the one in -Dir) and started again through
# Explorer. While the Watchy window is open, its exe is renamed to watchy.old.exe (the window keeps running) and the new
# one is put in place: the next start uses it; the old copy is removed by the next run. -Autostart: shortcut in the
# user's Startup folder.
# -DesktopShortcut: "Watchy" on the desktop. Nothing else on the machine is changed.
param(
    [string]$Dir = (Join-Path $env:LOCALAPPDATA 'Programs\Watchy'),
    [switch]$Portable,
    [switch]$Autostart,
    [switch]$DesktopShortcut,
    [switch]$NoStart
)
$ErrorActionPreference = 'Stop'
$src = Join-Path $PSScriptRoot 'target\release'
New-Item -ItemType Directory -Force $Dir | Out-Null
if ($Portable) {
    New-Item -ItemType Directory -Force (Join-Path $Dir 'data') | Out-Null
}

function Get-Running($name) {
    Get-Process -Name $name -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $Dir "$name.exe") }
}
$old = Join-Path $Dir 'watchy.old.exe'
if (Test-Path $old) {
    try { Remove-Item $old -Force -Confirm:$false -ErrorAction Stop } catch { "watchy.old.exe still in use, kept" }
}
foreach ($exe in 'watchy-watcher.exe', 'watchy.exe') {
    $from = Join-Path $src $exe
    $to = Join-Path $Dir $exe
    if ((Test-Path $to) -and (Get-FileHash $from).Hash -eq (Get-FileHash $to).Hash) {
        "{0,-20} unchanged" -f $exe
        continue
    }
    if ($exe -eq 'watchy.exe' -and (Get-Running 'watchy')) {
        if (Test-Path $old) {
            "watchy.exe           NOT updated: close both Watchy windows and run this script again"
            continue
        }
        Rename-Item $to 'watchy.old.exe'
        "watchy.exe           the open window keeps the old version; open Watchy again for the new one"
    }
    if ($exe -eq 'watchy-watcher.exe') {
        foreach ($p in (Get-Running 'watchy-watcher')) { Stop-Process -Id $p.Id -Confirm:$false; "stopped watcher $($p.Id)" }
        Start-Sleep -Milliseconds 500
    }
    Copy-Item $from $to -Force
    "{0,-20} {1,8:N0} KB" -f $exe, ((Get-Item $to).Length / 1KB)
}

$icon = Join-Path $Dir 'icon.ico'
Copy-Item (Join-Path $PSScriptRoot 'assets\icon.ico') $icon -Force

$shell = New-Object -ComObject WScript.Shell
function New-Shortcut($path, $target, $desc) {
    $s = $shell.CreateShortcut($path)
    $s.TargetPath = $target
    $s.WorkingDirectory = Split-Path $target
    $s.Description = $desc
    $s.IconLocation = "$icon,0"
    $s.Save()
    "shortcut: $path"
}
if ($Autostart) {
    New-Shortcut (Join-Path ([Environment]::GetFolderPath('Startup')) 'Watchy watcher.lnk') (Join-Path $Dir 'watchy-watcher.exe') 'Watchy watcher'
}
if ($DesktopShortcut) {
    New-Shortcut (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Watchy.lnk') (Join-Path $Dir 'watchy.exe') 'Watchy time tracker'
}
if (-not $NoStart) {
    if (-not (Get-Running 'watchy-watcher')) {
        & explorer.exe (Join-Path $Dir 'watchy-watcher.exe')
        Start-Sleep -Seconds 2
    }
    $p = Get-Running 'watchy-watcher'
    if ($p) { "watcher running, pid $($p.Id)" } else { "watcher NOT running" }
}
