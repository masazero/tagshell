# TagShell v0.3.0

**Windows 11 完全対応のネイティブメディアタグエディタ＆エクスプローラシェル拡張**  
往年の名作 `mp3infp` の「爆速・軽量・右クリックやプロパティ画面から即完結」の体験を、Rust と Pure Win32 ネイティブ実装で Windows 11 向けにゼロから再設計しました。

---

## 主な特徴（v0.3.0）

- **内蔵アップデート確認 ＆ ワンクリック更新** (`WinHTTP` 依存ゼロ実装)
  - 設定画面・タスクトレイ・スタートメニュー（`--check-update`）から GitHub Releases の最新版を即時確認
  - 新版があればリリースノートを表示し、インストーラ（`TagShell-Setup-*.exe`）を自動ダウンロードして安全に上書き更新（1日1回の自動確認 ON/OFF 切替可）
- **Windows 11 プロパティ画面「TagShell」タブ** (`IShellPropSheetExt`)
  - HiDPI（Per-Monitor V2）＆ ダークモード/ライトモード自動追従
  - カバーアートのプレビュー・変更・削除、メディア＆タグバージョン詳細表示
  - ファイルハンドルを即座に閉じる非ロック設計＆拡張タグ非破壊保存
- **Windows 11 新右クリックメニュー対応** (`IExplorerCommand` + Sparse Package)
  - トップレベルに **「TagShell でタグを編集」**（複数選択時は **「一括編集 (N件)」**）を表示
  - 編集画面は別プロセス（`tagshell.exe`）起動でエクスプローラを重くしない
- **ツールチップ＆ジャケット付きホバープレビュー**
  - **標準ツールチップ強化 (`IQueryInfo`)**: タイトル・アーティスト・アルバム・タグバージョン・コーデック・ビットレート・解像度/FPS 等を表示
  - **ジャケット付きホバーポップアップ (`--hover-daemon`)**: エクスプローラの外部で動く軽量常駐ヘルパー（タスクトレイ常駐）が、カーソルを合わせたメディアファイルの**ジャケット画像＋タグ詳細**を Win11 風ポップアップで表示（常に / Shift押下時 / Alt押下時 / OFF を設定可能）
- **タグバージョン詳細表示・互換性制御・拡張タグ**
  - `ID3v2.2 / v2.3 (UTF-16) / v2.4 (UTF-8)`、`ID3v1 / v1.1`、`APEv2`、`Vorbis Comments`、`MP4 iTunes`、`RIFF INFO`、`ASF` を正確に判別表示
  - MP3 書き込みバージョン選択（互換重視の **`ID3v2.3 UTF-16`** / `ID3v2.4 UTF-8` / 既存維持）
  - **ID3v2 ⇔ ID3v1 コピー**、**ID3v1 / APEv2 タグ削除**
  - **拡張タグ＆カスタムタグタブ**: 読み仮名ソート（`TitleSort` / `ArtistSort` / `AlbumSort`）、`BPM`、`ReplayGain`、歌詞（`Lyrics`）、自由な `KEY=VALUE` カスタムタグ編集
- **実用ツール群**
  - **文字化け修復（Shift_JIS / Latin-1 レスキュー）**: 古い MP3/WAV の文字化けをプレビュー確認付きで日本語へ復元
  - **ファイル名 ⇔ タグ相互変換 ＆ 自動連番**: `%track% - %artist% - %title%` などの書式で抽出・安全リネーム、複数選択のトラック番号自動連番 (`1/N...`)
  - **カバーアート `Ctrl+V` 貼り付け＆WIC自動リサイズ最適化**: クリップボード画像・D&D画像を最大辺指定（既定 1000px）へ自動縮小＆JPEG最適化
  - **タイムスタンプ保持**: Win32 `GetFileTime`/`SetFileTime` で作成・アクセス・更新日時を完全復元
- **列・詳細ペイン・カバーアートサムネイル拡張** (`IPropertyStore` / `IThumbnailProvider`)
  - `IInitializeWithStream`＋プロセス隔離（`DisableProcessIsolation = 0`）＋`catch_unwind` でエクスプローラの安定性を保護

---

## 対応フォーマット

| 種別 | 形式 | タグ閲覧 | タグ編集 | カバーアート | 技術情報 |
|---|---|:-:|:-:|:-:|:-:|
| **音声** | MP3 (ID3v2.3/v2.4 / ID3v1 / APEv2) | ○ | ○ | ○ | ○ |
| **音声** | FLAC | ○ | ○ | ○ | ○ |
| **音声** | M4A / M4B (AAC / ALAC) | ○ | ○ | ○ | ○ |
| **音声** | WAV (RIFF INFO / ID3v2) | ○ | ○ | ○ | ○ |
| **音声** | Ogg Vorbis / Opus | ○ | ○ | ○ | ○ |
| **音声** | APE (Monkey's Audio) | ○ | ○ | ○ | ○ |
| **音声** | WMA / ASF (Pure Rust) | ○ | ○ | ○ | ○ |
| **動画** | MP4 / M4V | ○ | ○ | ○ | ○ (コーデック/解像度/FPS等) |
| **動画** | MKV / MKA / WebM | ○ | - | ○ (添付画像) | ○ (コーデック/解像度/FPS等) |
| **動画** | AVI | ○ | - | - | ○ (FourCC/解像度/FPS等) |

---

## インストール方法（Windows 11）

[Releases](https://github.com/masazero/tagshell/releases) から最新版の以下をダウンロードします：

- **インストーラ版**: `TagShell-Setup-v0.3.0-x64.exe` を実行
- **ポータブル版**: `TagShell-x64.zip`（または `TagShell-arm64.zip`）を展開し、PowerShell で `.\install.ps1` を実行

アンインストールは「アプリと機能」または `.\uninstall.ps1` で綺麗に解除できます。

---

## コード署名ポリシー・セキュリティ（Code Signing Policy）

- 配布バイナリはすべて本公開リポジトリのソースコードから GitHub Actions（[`.github/workflows/ci.yml`](.github/workflows/ci.yml)）で自動ビルドされています。
- ビルド透明性・署名範囲・プライバシー方針の詳細は **[Code Signing Policy (`CODE_SIGNING_POLICY.md`)](CODE_SIGNING_POLICY.md)** をご覧ください。
- **License**: [MIT License](LICENSE)

---

## English Overview

**TagShell** is a free, open-source (MIT) native Windows 11 media tag editor and Explorer shell extension written in Rust + Pure Win32 (a modern spiritual successor to `mp3infp`).

- **Key Features**: Native Explorer property sheet tab (`IShellPropSheetExt`), Windows 11 context menu (`IExplorerCommand`), enhanced tooltips & hover artwork popup, full metadata read/edit for MP3 (ID3v2.3/v2.4/ID3v1/APEv2), FLAC, M4A/MP4, WAV, Ogg Vorbis/Opus, APE, WMA/ASF, plus MKV/WebM/AVI inspection, Shift_JIS mojibake rescue, filename-to-tag conversion, and timestamp preservation.
- **Download**: Get the latest Windows 11 x64 installer or portable ZIP on [GitHub Releases](https://github.com/masazero/tagshell/releases).
- **Code Signing Policy & Privacy**: See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md). TagShell collects zero telemetry and performs all tag operations strictly locally.

