# Code Signing Policy & Privacy Policy

## Status

- **Current status**: Preparing application for free Open Source code signing via **SignPath Foundation**. Existing releases prior to approval are unsigned; once approved, future official Windows releases will be signed via GitHub Actions and SignPath.io.
- **Planned attribution (upon approval)**: *Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).*

---

## Code Signing Policy

This policy applies to all official Windows release binaries and installers published for **TagShell** (`https://github.com/masazero/tagshell`).

### 1. Team Roles & Security

- **Committers / Authors**: Repository maintainer (`@masazero`), authorized to commit source code and build workflows to the `main` branch.
- **Reviewers**: Repository maintainer (`@masazero`) reviews all external pull requests before merging, with special attention to dependencies, build scripts, and `.github/workflows/` CI definitions.
- **Approvers**: Repository maintainer (`@masazero`) manually approves every signing request in SignPath before any release binary is signed.
- **Multi-Factor Authentication (MFA)**: All maintainers, committers, reviewers, and approvers are required to have MFA enabled on both GitHub and SignPath.

### 2. Build Provenance & Signing Scope

- **Trusted Build System**: All signed Windows binaries and installers are built exclusively from this public GitHub repository via GitHub Actions (`.github/workflows/ci.yml`) from verifiable source commits/tags. No locally built artifacts are submitted for signing.
- **Own Binaries Only**: Only binaries and installers authored and compiled by this project (`tagshell.exe`, `tagshell_ext.dll`, `TagShell-Setup-v<version>-x64.exe`) will be signed using the project's signing configuration. No third-party or upstream binaries are re-signed with TagShell's certificate.
- **License**: TagShell is distributed strictly under the OSI-approved **MIT License** (`LICENSE`), with no proprietary components or commercial dual-licensing.

---

## Privacy Policy

**This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.**

TagShell collects **zero** telemetry, analytics, crash reports, advertising IDs, or personal user data. All media metadata reading, tag editing, cover art resizing, and shell extension rendering happen strictly locally on the user's machine.

Network requests are made **only** to the following third-party public service when enabled or explicitly initiated by the user:

| Service | Purpose | Data Sent |
| :--- | :--- | :--- |
| **GitHub Releases API** (`api.github.com`, `github.com`) | Optional built-in update check & installer download (can be disabled in settings) | Repository release version check (`GET /repos/masazero/tagshell/releases/latest`) |

Please refer to GitHub's privacy policy for how it handles standard HTTPS API requests.

---

## 日本語サマリー（コード署名・プライバシーポリシー）

- **ライセンス・ビルド透明性**：TagShell は MIT ライセンスの完全オープンソースソフトであり、配布される Windows インストーラおよびバイナリはすべて本公開リポジトリから GitHub Actions 上で自動ビルドされます。
- **署名対象**：TagShell 本体の実行ファイル・シェル拡張 DLL およびインストーラのみを署名対象とします。
- **プライバシー**：TagShell はユーザーの個人情報・メディアファイル内容・利用統計・テレメトリを一切収集・送信しません。外部通信は設定で ON/OFF 可能なアップデート確認（GitHub Releases）のみに限定されます。
