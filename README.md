<div align="center">

# tuif

**PowerShell のための、Windows ネイティブな TUI ファイラー**

*A keyboard-driven TUI file manager built for Windows & PowerShell — in Rust.*

[![CI](https://github.com/Az-kijitra/tuif/actions/workflows/ci.yml/badge.svg)](https://github.com/Az-kijitra/tuif/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Az-kijitra/tuif)](https://github.com/Az-kijitra/tuif/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows)](#インストール)
[![PowerShell](https://img.shields.io/badge/shell-PowerShell%205.1%20%7C%207-5391FE?logo=powershell&logoColor=white)](#powershell-との統合)
[![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Ratatui-B7410E?logo=rust)](https://ratatui.rs/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

</div>

---

## なぜ tuif？

ターミナル用ファイラーの多くは Unix で生まれ、Windows は「一応動く」扱いです。パスの区切り、ドライブレター、ごみ箱、Shift_JIS のファイル名、エクスプローラーとのコピペといった Windows ならではの部分で引っかかりがちです。

**tuif は最初から Windows と PowerShell のために作っています。**

| | Windows / PowerShell 向けの作り込み |
|---|---|
| 📋 **エクスプローラーとコピペ** | `CF_HDROP` クリップボードに対応しています。エクスプローラーで `Ctrl+C` したファイルを tuif で `p`、tuif で `y` したファイルをエクスプローラーで `Ctrl+V`。 |
| 🗑️ **ごみ箱** | `d` で Windows のごみ箱へ移動します。完全削除は `D` だけ。 |
| 💾 **ドライブ** | `C:\` `D:\` などのドライブがツリーのルートに並びます。 |
| 🇯🇵 **日本語環境** | ビューアは UTF-8 / UTF-16 / Shift_JIS を自動判別します。ZIP は CP932 のエントリ名を文字化けせずに展開します。 |
| 🐚 **PowerShell の cd on exit** | `tf` で起動して `Ctrl+Q` で終了すると、そのとき開いていたフォルダへ PowerShell がそのまま `cd` します（`q` なら移動しません）。設定はインストーラーが `$PROFILE` に書き込みます。 |
| ⚡ **導入はワンライナー** | `irm ... \| iex` の 1 行で PATH・`$PROFILE`・設定ファイルまで準備します。管理者権限は不要です。 |
| 📦 **単体の exe** | 実行時の依存はありません。Rust 製のネイティブバイナリなので起動が速いです。 |

---

## インストール

PowerShell で次の 1 行を実行します。

```powershell
irm https://raw.githubusercontent.com/Az-kijitra/tuif/master/install.ps1 | iex
```

完了したら `tf` または `tuif` で起動できます。

インストーラーは次の処理を行います（管理者権限は不要です）。

- `%LOCALAPPDATA%\Programs\tuif` に `tuif.exe` を配置する
- ユーザー環境変数 `PATH` に追加する
- PowerShell の `$PROFILE` に `tf`（cd on exit）関数を登録する
- `%APPDATA%\tuif\config.toml` を生成する

<details>
<summary>ZIP から手動でインストールする</summary>

[Releases](https://github.com/Az-kijitra/tuif/releases) から `tuif-v*-windows-x86_64.zip` をダウンロードして解凍し、中にある `install.bat` をダブルクリック（またはターミナルで `.\install.bat`）で実行します。

PowerShell から `install.ps1` を直接実行する場合は、実行ポリシーを一時的にバイパスしてください。

```powershell
# PowerShell 7 の場合（Windows PowerShell 5.1 の場合は pwsh を powershell に変更）
pwsh -ExecutionPolicy Bypass -File .\install.ps1
```
</details>

<details>
<summary>ソースからビルドする（Rust 1.75 以上）</summary>

```powershell
git clone https://github.com/Az-kijitra/tuif.git
cd tuif
cargo install --path .
```
</details>

<details>
<summary>アンインストール</summary>

```powershell
irm https://raw.githubusercontent.com/Az-kijitra/tuif/master/uninstall.ps1 | iex
```

PATH と `$PROFILE` の登録も削除します。
</details>

### あると便利な外部ツール

tuif は単体で動きます。次のツールを入れると、ファジー検索やシンタックスハイライトなどが使えるようになります。

```powershell
winget install junegunn.fzf            # ファジー検索
winget install BurntSushi.ripgrep.MSVC # 全文検索
winget install sharkdp.bat             # ビューアのシンタックスハイライト
winget install hpjansson.Chafa         # 画像ビューア（Sixel 写真画質 / Symbols 表示）
winget install Microsoft.Edit          # Microsoft Edit (TUI テキストエディタ, Ctrl+Alt+M)
```

> **画像表示（Chafa）について**: `winget install hpjansson.Chafa`（または `scoop install chafa`）を実行して新しいターミナルを開き直すと、`Enter` や WT 分割ペインで画像を表示できます。Windows Terminal v1.22 以上では Sixel により写真画質で描画されます（詳細は [ユーザーマニュアル 1.1](docs/user_manual.md#11-画像表示用ツール-chafa-の導入手順) を参照）。

Markdown のプレビュー表示には `leaf` を使います（導入方法は [ユーザーマニュアル](docs/user_manual.md) を参照）。

アイコンを表示するには [Nerd Font](https://www.nerdfonts.com/) をターミナルのフォントに設定してください（使わない場合は `config.toml` で `icons = "unicode"` または `"ascii"` に変更します）。

---

## 主な機能

- **Vim 風のキー操作**: `h` `j` `k` `l` で移動、`gg` / `G` で先頭 / 末尾、`/` でインクリメンタル検索（正規表現にも切り替え可能）。
- **マウス操作**: クリック、`Ctrl` / `Shift` + クリックでの複数選択、ダブルクリック、右クリックメニュー、ホイール。Drives / Tree と Files の境界は左右にドラッグして幅を変更できます。
- **高速ファイル操作**: `y` コピー / `x` 切り取り / `p` 貼り付け / `r` リネーム / `a` 新規ファイル / `A` 新規フォルダ。Rust 並列コピー＋Win32 `CopyFileExW`（非バッファ I/O）と、大規模転送時の `robocopy` / `FastCopy` 自動切替（`[transfer] backend = "auto"`）に対応。`Esc` で即時中断、同名ファイルは衝突解決ダイアログを表示します。
- **内蔵ビューア（テキスト・Markdown・画像）**: `Enter` でテキスト / ソースコード / Markdown（ビューア内検索 `/` `n` `N` 対応）および画像（`chafa` による Sixel 写真画質 / Symbols 表示、`m` で切替）を表示します。
- **Windows Terminal 分割ペイン連携**: `Ctrl+\`（または `tuif --split`、既存右ペインで `tfp`）でコンパニオンペインを接続し、ビューア（テキスト・画像、`Alt+P` ライブプレビュー対応）・エディタ（`nvim` 等）・非管理者スクリプト実行結果を別ペインへ統合表示します（左ペインから `Alt+J`/`Alt+K` でスクロール可能、`tuif` 終了時に自動クローズ）。
- **ZIP**: `z` で圧縮、`Z` で展開。
- **プロパティ編集（単一対象）**: `i` キーや右クリックメニューから Windows 標準のプロパティ画面（属性・ブロック解除・セキュリティ/ACL・詳細情報）を開けます。`config.toml` の `[properties]` で任意の外部プロパティツール（`BulkFileChanger` 等）への差し替えにも対応します（複数選択時は誤編集防止のため中断）。
- **SFTP**: `Ctrl+S` で接続マネージャーを開きます。ホスト鍵は初回接続時に確認して保存し（TOFU）、パスワードは Windows 資格情報マネージャーに保存します。
- **外部ツール連携・スクリプト実行**: fzf / ripgrep / bat / Neovim / Microsoft Edit (`edit`) / Lazygit / VS Code / pwsh を起動できます。`.ps1` / `.bat` / `.cmd` / `.py` は `e` キーや右クリックメニューから**非管理者／管理者権限（UAC）を選んで実行**できます。任意のアプリを `config.toml` でキーに割り当てることもできます。
- **履歴とジャンプリスト**: `Ctrl+Y` で訪問履歴、`m` / `Ctrl+J` でブックマーク。
- **カスタマイズ**: テーマ 6 種、色の個別上書き、キーマップの変更、アイコン（Nerd Font / Unicode / ASCII）。

### よく使うキー

| キー | 動作 | キー | 動作 |
|---|---|---|---|
| `h` `j` `k` `l` | 移動 | `Enter` | 開く / ビューア |
| `Backspace` | 親フォルダへ | `o` | 既定のアプリで開く |
| `Space` | 選択 | `e` | スクリプト実行 (`.ps1`/`.bat`/`.cmd`/`.py`) |
| `y` / `x` / `p` | コピー / 切り取り / 貼り付け | `/` | 絞り込み検索 |
| `d` / `D` | ごみ箱へ / 完全削除 | `Ctrl+P` | ファイル名ファジー検索 |
| `r` | リネーム | `Ctrl+G` | 全文検索 |
| `i` | プロパティ編集（単一対象） | `Ctrl+S` | SFTP 接続 |
| `z` / `Z` | ZIP 圧縮 / 展開 | `Ctrl+\` | WT 分割ペイン開閉 |
| `;` | アクションメニュー | `Alt+P` / `Alt+J` `K` | ライブプレビュー / 右ペインスクロール |
| `q` / `Ctrl+Q` | 終了 / 終了してそのフォルダへ cd | | |

すべてのキーは [ユーザーマニュアル](docs/user_manual.md#31-既定のキー割り当て-vim-like) にあります。

---

## PowerShell との統合

`tf` は、インストーラーが `$PROFILE` に登録する小さな関数です。

```powershell
PS C:\Users\me> tf          # tuif でフォルダを移動して Ctrl+Q で終了すると…
PS D:\work\project>         # PowerShell もそのフォルダに移動している
```

tuif の中からは `Ctrl+Alt+C` で pwsh を開けるので、tuif とシェルを行き来しながら作業できます。

---

## 設定

```powershell
tuif --config       # config.toml を既定のエディタで開く
tuif --config-dir   # %APPDATA%\tuif をエクスプローラーで開く
```

```toml
theme = "catppuccin"

[layout]
icons = "nerd"            # "nerd" | "unicode" | "ascii" | "none"

[keymap]
copy = "y, Ctrl+C"
```

設定項目の一覧は [ユーザーマニュアル](docs/user_manual.md) にあります。

---

## よくある質問

<details>
<summary>「Windows によって PC が保護されました」と表示される</summary>

`tuif.exe` にはコード署名をしていないため、ブラウザでダウンロードした ZIP から実行すると SmartScreen の警告が出ることがあります。リリースに添付した `.sha256` とハッシュが一致することを確認してから、「詳細情報」→「実行」を選んでください。

```powershell
Get-FileHash .\tuif.exe -Algorithm SHA256
```

ワンライナーのインストーラーはダウンロードした `tuif.exe` を `tuif.exe.sha256` と自動で照合し、一致しない場合はインストールを中止します。
</details>

<details>
<summary>ZIP の <code>install.ps1</code> がデジタル署名エラーで実行できない</summary>

ブラウザでダウンロードしたファイルには「インターネットから取得した」印が付くため、PowerShell の実行ポリシーにより署名のない `.ps1` スクリプトの実行が止められます。

最も簡単な方法は、ZIP に同梱されている **`install.bat`** をダブルクリック（または `.\install.bat` で実行）することです。内部で `-ExecutionPolicy Bypass` を付けて `install.ps1` を呼び出します。

`install.ps1` を直接実行したい場合は、次のいずれかを実行してください。

```powershell
# 方法 1: 今回だけ実行ポリシーをバイパスして実行する
pwsh -ExecutionPolicy Bypass -File .\install.ps1
# (Windows PowerShell 5.1 の場合: powershell -ExecutionPolicy Bypass -File .\install.ps1)

# 方法 2: ブロック属性を解除してから実行する（ExecutionPolicy が RemoteSigned の場合）
Get-ChildItem -Recurse | Unblock-File
.\install.ps1
```
</details>

<details>
<summary>アイコンが「□」や「?」になる</summary>

ターミナルのフォントが Nerd Font ではありません。[Nerd Font](https://www.nerdfonts.com/) を入れてターミナルのフォントに設定するか、`config.toml` の `[layout]` で `icons = "unicode"`（絵文字）または `icons = "ascii"` に変更してください。
</details>

<details>
<summary>画像が表示されない（<code>chafa.exe not found</code>）</summary>

画像ビューアには外部ツール [Chafa](https://github.com/hpjansson/chafa) が必要です。PowerShell で以下を実行してから、新しい Windows Terminal ウィンドウを開き直してください。

```powershell
winget install hpjansson.Chafa
# または Scoop をお使いの場合:
scoop install chafa
```

Windows Terminal v1.22 以上では自動的に Sixel（写真画質）で表示されます。表示中に `m` を押すと Symbols（文字アート）表示へ切り替えられます。手動配置した `chafa.exe` を使う場合は、`tuif --config` で `[viewer]` に `chafa_path = "C:\\path\\to\\chafa.exe"` を指定してください。
</details>

<details>
<summary><code>tf</code> が見つからない</summary>

`tf` はインストールしたウィンドウと、その後に開いた PowerShell で使えます。インストール前から開いていた別のウィンドウでは、`. $PROFILE` を実行するか開き直してください。実行ポリシーで `$PROFILE` の読み込みが止められている場合は、`Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` で許可できます。
</details>

---

## ドキュメント

- [ユーザーマニュアル](docs/user_manual.md)
- [変更履歴 (CHANGELOG)](CHANGELOG.md)
- [貢献ガイド (CONTRIBUTING)](CONTRIBUTING.md): ビルド方法、PR の流れ、仕様書と開発パイプライン
- [セキュリティポリシー (SECURITY)](SECURITY.md): 脆弱性の報告方法、認証情報の扱い

## ライセンス

[MIT License](LICENSE)
