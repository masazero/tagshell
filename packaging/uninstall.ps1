#Requires -Version 5.1
<#
.SYNOPSIS
  TagShell アンインストールスクリプト
#>
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "TagShell"),
    [switch]$RemoveConfig
)

$ErrorActionPreference = "Continue"

Write-Host "=== TagShell アンインストール開始 ===" -ForegroundColor Cyan

# 1. Remove Sparse Package
$pkg = Get-AppxPackage -Name "TagShell.ExplorerExtension" -ErrorAction SilentlyContinue
if ($pkg) {
    Write-Host "[1/3] Windows 11 Sparse Package を解除中..." -ForegroundColor Yellow
    $pkg | Remove-AppxPackage
}

# 2. Unregister COM handlers
$exe = Join-Path $InstallDir "tagshell.exe"
if (Test-Path $exe) {
    Write-Host "[2/3] COM シェル拡張の登録を解除中..." -ForegroundColor Yellow
    Start-Process -FilePath $exe -ArgumentList "--unregister" -Wait
}

# 3. Remove shortcut and files
Write-Host "[3/3] ショートカットとファイルを削除中..." -ForegroundColor Yellow
$lnkPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\TagShell 設定.lnk"
if (Test-Path $lnkPath) {
    Remove-Item $lnkPath -Force
}

if (Test-Path $InstallDir) {
    try {
        Remove-Item $InstallDir -Recurse -Force -ErrorAction Stop
    } catch {
        Write-Warning "一部のDLLがエクスプローラにロックされている可能性があります。サインアウトまたはエクスプローラ再起動後に $InstallDir を削除してください。"
    }
}

if ($RemoveConfig) {
    $cfgDir = Join-Path $env:APPDATA "TagShell"
    if (Test-Path $cfgDir) {
        Remove-Item $cfgDir -Recurse -Force
    }
}

Write-Host "=== アンインストール完了 ===" -ForegroundColor Green
