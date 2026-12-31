# TagShell

**Windows 11 完全対応のネイティブメディアタグエディタ＆エクスプローラシェル拡張**  
往年の名作 `mp3infp` の「爆速・軽量・右クリックやプロパティ画面から即完結」の体験を、Rust と Pure Win32 ネイティブ実装で Windows 11 向けにゼロから再設計しました。

---

## 主な特徴

- **Windows 11 プロパティ画面「TagShell」タブ** (`IShellPropSheetExt`)
  - HiDPI（Per-Monitor V2）＆ ダークモード/ライトモード自動追従
  - カバーアートのプレビュー・変更・削除、メディア技術情報表示
  - ファイルハンドルを開きっぱなしにせずロックを防止
- **Windows 11 新右クリックメニュー対応** (`IExplorerCommand` + Sparse Package)
  - 「その他のオプションを表示」の奥に隠れず、トップレベルに **「TagShell でタグを編集」**（複数選択時は **「一括編集 (N件)」**）を表示
  - 編集ウィンドウ本体は別プロセス（`tagshell.exe`）で高速起動するためエクスプローラを重くしない
- **エクスプローラの列・詳細ペイン・ツールチップ＆サムネイル拡張** (`IPropertyStore` / `IThumbnailProvider`)
  - Windows の **プロセス隔離（`dllhost.exe` / `prevhost.exe`）＋ `IStream` 読み込み＋Rust メモリ安全性＆`catch_unwind` ガード** により、壊れたメディアファイルでも `explorer.exe` を道連れにしない設計
  - 拡張子ごとに ON/OFF 可能（初期設定では Windows 11 標準が弱い OGG / Opus / APE / MKV / WebM 等を対象とし、Windows 標準ハンドラとの競合を回避）
- **更新日時（タイムスタンプ）保持機能**
  - タグ保存前に Win32 `GetFileTime` で作成日時・アクセス日時・更新日時を退避し、保存後に `SetFileTime` で完全復元（設定＆画面チェックボックスで切替可）
- **Pure Win32 ネイティブ単体エディタ＆設定ツール** (`tagshell.exe`)
  - 外部ランタイム不要・依存ゼロ・瞬時起動
  - 複数ファイル一括タグ編集（値が異なる項目は `<複数の値>` として安全に維持）
  - 画像ファイルのドラッグ＆ドロップでそのままカバーアート設定・カバーアート抽出保存

---

## 対応フォーマット

| 種別 | 形式 | タグ閲覧 | タグ編集 | カバーアート | 技術情報 |
|---|---|:-:|:-:|:-:|:-:|
| **音声** | MP3 (ID3v2 / ID3v1同期 / APEv2) | ○ | ○ | ○ | ○ |
| **音声** | FLAC | ○ | ○ | ○ | ○ |
| **音声** | M4A / M4B (AAC / ALAC) | ○ | ○ | ○ | ○ |
| **音声** | WAV (RIFF INFO / ID3v2) | ○ | ○ | ○ | ○ |
| **音声** | Ogg Vorbis / Opus | ○ | ○ | ○ | ○ |
| **音声** | APE (Monkey's Audio) | ○ | ○ | ○ | ○ |
| **音声** | WMA / ASF (Pure Rust パーサ) | ○ | ○ | ○ | ○ |
| **動画** | MP4 / M4V | ○ | ○ | ○ | ○ (コーデック/解像度/FPS等) |
| **動画** | MKV / MKA / WebM | ○ | - | ○ (添付画像) | ○ (コーデック/解像度/FPS等) |
| **動画** | AVI | ○ | - | - | ○ (FourCC/解像度/FPS等) |

---

## プロジェクト構成

```text
├── crates/
│   ├── core-meta/     # メタデータ読み書きエンジン (lofty + Pure Rust WMA/MP4/MKV/AVI + タイムスタンプ保持 + 一括編集)
│   ├── shell-ext/     # Windows 11 COM シェル拡張 DLL (tagshell_ext.dll)
│   └── editor-app/    # Pure Win32 ネイティブGUI タグエディタ＆設定アプリ (tagshell.exe)
├── packaging/
│   ├── AppxManifest.xml  # Windows 11 Sparse Package マニフェスト
│   ├── installer.iss     # Inno Setup GUI インストーラ定義
│   ├── install.ps1       # ポータブル導入スクリプト
│   └── uninstall.ps1     # アンインストールスクリプト
└── .github/workflows/ci.yml  # Windows x64 / ARM64 自動ビルド＆パッケージング
```

---

## インストール方法（Windows 11）

GitHub Actions の Artifacts（または Releases）から以下をダウンロードします：

- **インストーラ版**: `TagShell-Setup-x64.exe` を実行
- **ポータブル版**: `TagShell-x64.zip`（または `TagShell-arm64.zip`）を展開し、PowerShell で `.\install.ps1` を実行
  - ※ Windows 11 新右クリックメニュー用のテスト署名 Sparse Package を登録する場合、管理者 PowerShell で `.\install.ps1` を実行してください（通常権限でもプロパティタブ・列拡張・クラシック右クリックメニューは動作します）。

アンインストールは「アプリと機能」または `.\uninstall.ps1` で綺麗に解除できます。

---

## ローカルビルド（Windows 11）

```powershell
cargo test --workspace
cargo build --release --workspace
```

ビルド成果物は `target\release\tagshell.exe` と `target\release\tagshell_ext.dll` に出力されます。
