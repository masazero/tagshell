#Requires -Version 5.1
<#
.SYNOPSIS
  TagShell Windows 11 インストーラスクリプト（ポータブル配布用）
.DESCRIPTION
  1. tagshell.exe と tagshell_ext.dll を %LOCALAPPDATA%\TagShell へ配置
  2. COM シェル拡張（プロパティ画面タブ・列/詳細ペイン・サムネイル）を登録
  3. Windows 11 新右クリックメニュー用の Sparse Package (MSIX) を登録
#>
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "TagShell"),
    [switch]$SkipSparsePackage
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path

Write-Host "=== TagShell インストール開始 ===" -ForegroundColor Cyan

New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

foreach ($file in @("tagshell.exe", "tagshell_ext.dll")) {
    $src = Join-Path $ScriptDir $file
    if (-not (Test-Path $src)) {
        throw "必須ファイルが見つかりません: $src"
    }
    Copy-Item -Path $src -Destination (Join-Path $InstallDir $file) -Force
}

# 1. Register COM shell extensions (Property Sheet, Property Handler, Thumbnail Provider, Classic Verb)
Write-Host "[1/3] COM シェル拡張を登録中..." -ForegroundColor Yellow
$exe = Join-Path $InstallDir "tagshell.exe"
$proc = Start-Process -FilePath $exe -ArgumentList "--register" -Wait -PassThru
if ($proc.ExitCode -ne 0) {
    Write-Warning "COM 登録で終了コード $($proc.ExitCode) が返りました。設定画面から再試行できます。"
}

# 2. Register Windows 11 Sparse Package for Top-Level Modern Context Menu
$msix = Join-Path $ScriptDir "TagShellSparse.msix"
$cer  = Join-Path $ScriptDir "TagShellDev.cer"

if (-not $SkipSparsePackage -and (Test-Path $msix)) {
    Write-Host "[2/3] Windows 11 新右クリックメニュー (Sparse Package) を登録中..." -ForegroundColor Yellow
    if (Test-Path $cer) {
        try {
            $isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
            if ($isAdmin) {
                Import-Certificate -FilePath $cer -CertStoreLocation "Cert:\LocalMachine\TrustedPeople" | Out-Null
            } else {
                Import-Certificate -FilePath $cer -CertStoreLocation "Cert:\CurrentUser\TrustedPeople" | Out-Null
            }
        } catch {
            Write-Warning "証明書の自動インポートに失敗しました（テスト署名パッケージの場合は管理者権限で実行するか開発者モードを有効にしてください）: $_"
        }
    }
    try {
        Add-AppxPackage -Path $msix -ExternalLocation $InstallDir -ForceApplicationShutdown
        Write-Host "  Sparse Package 登録完了！" -ForegroundColor Green
    } catch {
        Write-Warning "Sparse Package の登録をスキップしました: $_"
        Write-Host "  ※ テスト署名パッケージを登録するには、このスクリプトを管理者 PowerShell で実行してください。" -ForegroundColor DarkYellow
        Write-Host "  ※ プロパティ画面の TagShell タブとクラシック右クリックメニューは既に利用可能です。" -ForegroundColor DarkYellow
    }
} else {
    Write-Host "[2/3] Sparse Package はスキップされました。" -ForegroundColor Gray
}

# 3. Create Start Menu shortcut
Write-Host "[3/3] スタートメニューにショートカットを作成中..." -ForegroundColor Yellow
$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$lnkPath = Join-Path $startMenu "TagShell 設定.lnk"
$wshell = New-Object -ComObject WScript.Shell
$sc = $wshell.CreateShortcut($lnkPath)
$sc.TargetPath = $exe
$sc.Arguments = "--settings"
$sc.WorkingDirectory = $InstallDir
$sc.Description = "TagShell 設定＆シェル拡張管理"
$sc.Save()

Write-Host ""
Write-Host "=== インストール完了！ ===" -ForegroundColor Green
Write-Host "インストール先: $InstallDir"
Write-Host "※ エクスプローラの反映に数秒かかる場合があります。反映されない場合はエクスプローラを再起動してください。"
