$ErrorActionPreference = "Stop"

$installDir = Join-Path $env:LOCALAPPDATA "Programs\Fed"
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

$exeSrc = Join-Path $PSScriptRoot "fed.exe"
$exeDst = Join-Path $installDir "fed.exe"
Copy-Item -Path $exeSrc -Destination $exeDst -Force

$wsh = New-Object -ComObject WScript.Shell

$startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$startShortcut = $wsh.CreateShortcut((Join-Path $startMenuDir "Fed.lnk"))
$startShortcut.TargetPath = $exeDst
$startShortcut.WorkingDirectory = $installDir
$startShortcut.Description = "Fed Code Editor"
$startShortcut.Save()

$desktopDir = [Environment]::GetFolderPath("Desktop")
if (Test-Path $desktopDir) {
    $deskShortcut = $wsh.CreateShortcut((Join-Path $desktopDir "Fed.lnk"))
    $deskShortcut.TargetPath = $exeDst
    $deskShortcut.WorkingDirectory = $installDir
    $deskShortcut.Description = "Fed Code Editor"
    $deskShortcut.Save()
}

$uninstallScript = Join-Path $installDir "uninstall.ps1"
@"
Remove-Item -Force -ErrorAction SilentlyContinue "$startMenuDir\Fed.lnk"
Remove-Item -Force -ErrorAction SilentlyContinue "$desktopDir\Fed.lnk"
Remove-Item -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Fed" -Recurse -Force -ErrorAction SilentlyContinue
Start-Process cmd -ArgumentList '/c timeout /t 2 >nul & rmdir /s /q "$installDir"' -WindowStyle Hidden
"@ | Set-Content -Path $uninstallScript -Encoding UTF8

$regKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Fed"
New-Item -Path $regKey -Force | Out-Null
Set-ItemProperty -Path $regKey -Name "DisplayName" -Value "Fed"
Set-ItemProperty -Path $regKey -Name "DisplayVersion" -Value "0.1.0"
Set-ItemProperty -Path $regKey -Name "Publisher" -Value "unt1tler"
Set-ItemProperty -Path $regKey -Name "InstallLocation" -Value $installDir
Set-ItemProperty -Path $regKey -Name "DisplayIcon" -Value $exeDst
Set-ItemProperty -Path $regKey -Name "UninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$uninstallScript`""

Start-Process -FilePath $exeDst
