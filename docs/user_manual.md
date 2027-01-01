# `tuif` ユーザーマニュアル (0.5.0)

`tuif` は、Windows PowerShell 環境で動作するキーボード主体 (Vim-like) かつ Windows エクスプローラー互換のマウス操作・SFTP リモート接続（WinSCP ライク機能）を備えた CUI/TUI ファイラーです。

---

## 目次

1. [前提・連携ソフトウェアのインストール方法](#1-前提連携ソフトウェアのインストール方法)
   - [1.1 画像表示用ツール `chafa` の導入手順](#11-画像表示用ツール-chafa-の導入手順)
2. [設定フォルダーと構成ファイル](#2-設定フォルダーと構成ファイル)
   - [2.1 %APPDATA% の確認・アクセス方法](#21-appdata-の確認アクセス方法)
3. [画面構成と基本操作](#3-画面構成と基本操作)
   - [3.1 既定のキー割り当て (Vim-like)](#31-既定のキー割り当て-vim-like)
   - [3.2 マウス操作 (Windows エクスプローラー互換)](#32-マウス操作-windows-エクスプローラー互換)
4. [内蔵ビューア (テキスト・ソースコード・Markdown・画像)](#4-内蔵ビューア-テキストソースコードmarkdown画像)
   - [4.1 内蔵ビューア内のキー操作](#41-内蔵ビューア内のキー操作)
   - [4.2 ビューア内検索の使い方](#42-ビューア内検索の使い方)
   - [4.3 画像ビューア (`chafa` 連携)](#43-画像ビューア-chafa-連携)
5. [外部 CUI / GUI ツール連携](#5-外部-cui--gui-ツール連携)
   - [5.1 登録済みツール一覧](#51-登録済みツール一覧)
   - [5.2 `fzf` + `ripgrep` による高速ファジー検索・全文検索](#52-fzf--ripgrep-による高速ファジー検索全文検索)
   - [5.3 外部アプリのカスタマイズ (`config.toml`)](#53-外部アプリのカスタマイズ-configtoml)
6. [【オプション】PowerShell カレントディレクトリ追従の設定方法と使い方 (`cd on exit`)](#6-オプションpowershell-カレントディレクトリ追従の設定方法と使い方-cd-on-exit)
7. [SFTP リモート接続・ファイル管理 (WinSCP ライク機能)](#7-sftp-リモート接続ファイル管理-winscp-ライク機能)
   - [7.1 接続プロファイル管理 (`Ctrl+S`)](#71-接続プロファイル管理-ctrls)
   - [7.2 ホスト鍵の確認 (TOFU: Trust on First Use)](#72-ホスト鍵の確認-tofu-trust-on-first-use)
   - [7.3 Drives / Tree ペインでのリモートツリー表示](#73-drives--tree-ペインでのリモートツリー表示)
   - [7.4 ローカル ⇔ リモート間のファイル転送・遠隔操作](#74-ローカル--リモート間のファイル転送遠隔操作)
   - [7.5 ファイル転送の動作中表示と中断](#75-ファイル転送の動作中表示と中断)
   - [7.6 同名ファイルの衝突確認ダイアログ (衝突解決)](#76-同名ファイルの衝突確認ダイアログ-衝突解決)
8. [トラブルシューティング / FAQ](#8-トラブルシューティング--faq)
9. [テーマ・配色のカスタマイズ (`config.toml`)](#9-テーマ配色のカスタマイズ-configtoml)
10. [動作オプション・レイアウト設定 (`config.toml`)](#10-動作オプションレイアウト設定-configtoml)
11. [キーマップのカスタマイズ (`[keymap]`)](#11-キーマップのカスタマイズ-keymap)
12. [設定ファイル (`config.toml`) の完全サンプル](#12-設定ファイル-configtoml-の完全サンプル)

---

## 1. 前提・連携ソフトウェアのインストール方法

`tuif` は単体でもフル機能で動作しますが、外部ツール連携や内蔵ビューアのシンタックスハイライト・Markdown プレビュー、`fzf` + `ripgrep` による高速検索機能を最大限活用するため、以下のツールのインストールを推奨します。

PowerShell 上で以下のコマンドを実行してインストールできます。

| ツール | 用途 | インストールコマンド (PowerShell) |
|---|---|---|
| **PowerShell 7 (`pwsh`)** | サブシェル起動 (`Ctrl+Alt+C`) | `winget install Microsoft.PowerShell` |
| **Neovim (`nvim`)** | エディタ起動 (`Ctrl+Alt+V`) | `winget install Neovim.Neovim` |
| **Microsoft Edit (`edit`)** | 軽量 TUI エディタ起動 (`Ctrl+Alt+M`) ※ Windows 11 25H2 以降は標準同梱 | `winget install Microsoft.Edit` |
| **Lazygit (`lazygit`)** | Git クライアント起動 (`Ctrl+Alt+G`) | `winget install JesseDuffield.lazygit` |
| **bat (`bat`)** | 内蔵ビューア・`fzf` プレビューのシンタックスハイライト / ページャ表示 (`Ctrl+Alt+B`) | `winget install sharkdp.bat` |
| **fzf (`fzf`)** | ファイル名ファジー検索 (`Ctrl+P`) / 全文検索 (`Ctrl+G`) / フォルダジャンプ (`f`) | `winget install junegunn.fzf` |
| **ripgrep (`rg`)** | 再帰ファイル列挙およびファイル内容の超高速全文検索 (`Ctrl+P` / `Ctrl+G`) | `winget install BurntSushi.ripgrep.MSVC` |
| **VSCode (`Code.exe`)** | GUI エディタ起動 (`Ctrl+Alt+O`) | `winget install Microsoft.VisualStudioCode` |
| **chafa (`chafa`)** | 内蔵・WT 分割ペインでの画像表示（Sixel 写真画質 / Symbols） | `winget install hpjansson.Chafa` |
| **leaf (`leaf`)** | 内蔵ビューアの Markdown プレビュー表示 | `irm https://leaf.rivolink.mg/install.ps1 \| iex` |

> **補足**: インストール後、`PATH` 環境変数を反映させるために PowerShell を再起動してください（`leaf` は `%LOCALAPPDATA%\Programs\leaf\leaf.exe` にインストールされた場合、`PATH` 再読込前でも `tuif` が自動検出します）。

### 1.1 画像表示用ツール `chafa` の導入手順

`tuif` の画像表示機能（内蔵ビューアおよび Windows Terminal 分割ペイン表示）は、外部ツール **[Chafa](https://github.com/hpjansson/chafa)** を利用します。以下のいずれかの方法で `chafa.exe` を導入してください。

#### 方法 1: WinGet でインストール（推奨）
```powershell
winget install hpjansson.Chafa
```

#### 方法 2: Scoop でインストール
```powershell
scoop install chafa
```

#### 方法 3: 手動で配置する場合
1. [Chafa の公式サイト / リリースページ](https://github.com/hpjansson/chafa) から Windows 版バイナリ（`chafa.exe`）を入手し、任意のフォルダへ展開します。
2. 展開先フォルダをユーザー環境変数 `PATH` に追加するか、`tuif --config` で開く `config.toml` にフルパスを指定します：
   ```toml
   [viewer]
   chafa_path = "C:\\Tools\\chafa\\chafa.exe"
   ```

#### 導入確認と推奨端末
1. インストール後、**新しい Windows Terminal（PowerShell）ウィンドウを開き**、以下を実行してバージョンが表示されれば準備完了です：
   ```powershell
   chafa --version
   ```
   （※ `tuif` は `PATH` に加え WinGet のリンクフォルダ `%LOCALAPPDATA%\Microsoft\WinGet\Links\chafa.exe` や Scoop の `%USERPROFILE%\scoop\shims\chafa.exe` も自動探索します）
2. **写真画質（Sixel）での表示**: **Windows Terminal v1.22 以降** をお使いの場合、`tuif` は自動的に Sixel グラフィックスで鮮明に画像を表示します。Sixel 非対応の端末では自動的に 24-bit TrueColor の文字アート（Symbols）表示へ切り替わります。

---

## 2. 設定フォルダーと構成ファイル

設定ファイルは `%APPDATA%\tuif`（通常は `C:\Users\<ユーザー名>\AppData\Roaming\tuif`）に保存されます。

| ファイル | 内容 |
|---|---|
| `config.toml` | キー割り当て (`[keymap]` / `[input_keymap_custom]`)、テーマ・配色 (`[theme]` / `[colors]`)、動作・レイアウト (`[general]` / `[layout]`)、高速転送 (`[transfer]`)、WT 分割ペイン (`[pane]`)、画像ビューア (`[viewer]`)、プロパティツール (`[properties]`)、外部アプリ定義 (`[[external_apps]]`) |
| `navigation.toml` | 訪問履歴 (`history`) とジャンプリスト (`jump_list`) |
| `ui-state.toml` | ツリー・隠しファイル・サイズ列・更新日時列の表示状態、ソート条件 |
| `connections.toml` | SFTP 接続プロファイル一覧 (接続先ホスト、ポート、ユーザー名、初期ディレクトリ等) |
| `known_hosts.toml` | SFTP 接続先の SSH ホスト鍵 (SHA256 フィンガープリント) キャッシュ |

> **セキュリティについて**: SFTP のログインパスワードを保存する場合、平文の設定ファイルには一切書き込まれず、Windows OS 標準の **Windows 資格情報マネージャー** (`Windows Credential Manager`) 内に暗号化保管されます。

### 2.1 設定ファイル・フォルダへの素早いアクセス

`tuif` には設定ファイルやフォルダを一瞬で開くためのコマンドラインオプションが用意されています。深い階層の `AppData` を手動で探す必要はありません：

```powershell
# 設定ファイル (config.toml) を既定のテキストエディタで直接開く (未作成時は初期テンプレートを自動生成)
tuif --config

# 設定フォルダ (%APPDATA%\tuif) をエクスプローラーで直接開く
tuif --config-dir

# config.toml が無ければ初期テンプレートを作成するだけ (エディタは開かない。既存ファイルは変更しない)
tuif --init-config
```

#### 手動で確認・アクセスする場合
`%APPDATA%` は Windows における各ユーザーのアプリケーション設定保存先フォルダ（`AppData\Roaming`）を指す環境変数です。以下のいずれかの方法でも確認・アクセスできます：

1. **PowerShell でパスを確認する**:
   ```powershell
   $env:APPDATA
   # 出力例: C:\Users\ユーザー名\AppData\Roaming
   ```
2. **PowerShell から tuif 設定フォルダをエクスプローラーで直接開く**:
   ```powershell
   explorer "$env:APPDATA\tuif"
   ```
3. **「ファイル名を指定して実行」で開く**:
   - キーボードの `Win + R` キーを押して実行ダイアログを開きます。
   - 名前に `%APPDATA%\tuif`（または親フォルダを開く場合は `%APPDATA%`）と入力して `Enter` を押すと、直接エクスプローラーでフォルダが開きます。
4. **コマンドプロンプト (cmd.exe) で確認する**:
   ```cmd
   echo %APPDATA%
   ```

---

## 3. 画面構成と基本操作

画面は上から **メニューバー**、**パスバー (および検索バー)**、**メイン領域 (Drives / Tree ペイン＋マルチカラム Files ペイン)**、**ステータスバー** の4段で構成されます。

- **マルチカラム表示**: ファイル一覧はターミナルの縦幅に合わせて1列あたりの行数が自動調整され、収まらない項目は右側の列へ折り返して表示されます。
- **親フォルダ移動時のカーソル保持**: 下位フォルダから上位フォルダへ移動した際、直前まで入っていた下位フォルダの位置にカーソルが保持されます。

### 3.1 既定のキー割り当て (Vim-like)

| 操作 | 既定のキー | アクションID (`config.toml`) |
|---|---|---|
| 上へ移動 | `k` または `↑` | `move_up` |
| 下へ移動 | `j` または `↓` | `move_down` |
| 左へ移動 (一覧:左の列へ / ツリー:折畳・親フォルダへ) | `h` または `←` | `move_left` |
| 右へ移動 (一覧:右の列へ / ツリー:展開・子フォルダへ) | `l` または `→` | `move_right` |
| 先頭へ移動 | `gg` または `Home` | `move_top` |
| 末尾へ移動 | `G` (`Shift+G`) または `End` | `move_bottom` |
| 前のページ (1列分上へ) | `Ctrl+U` または `PageUp` | `page_up` |
| 次のページ (1列分下へ) | `Ctrl+D` または `PageDown` | `page_down` |
| ツリー⇔一覧フォーカス切替 | `Tab` | (固定) |
| 選択切替 (ツリーでは展開/折畳) | `Space` または `v` | `select_toggle` |
| すべて選択 | `V` (`Shift+V`) または `Ctrl+A` | `select_all` |
| 選択解除 / 検索クリア | `Esc` | `clear_selection` |
| 開く (フォルダ移動 / 内蔵ビューア) | `Enter` | `open` |
| Windows の既定のアプリで開く (ダブルクリック相当) | `o` または `Shift+Enter` | `open_default` |
| スクリプト実行 (`.ps1` / `.bat` / `.cmd` / `.py`, 非管理者・管理者選択) | `e` | `run_script` |
| ファイル・フォルダのプロパティを開く（単一対象） | `i` | `properties` |
| 親フォルダーへ | `Backspace` または `-` | `go_parent` |
| パス欄へ直接入力 | `Ctrl+L` | `focus_path` |
| 検索フィルタ (現在のフォルダ内) | `/` (入力中に `Ctrl+R` で正規表現切替) | `search` |
| 再帰ファイル名ファジー検索 (`fzf` + `rg`) | `Ctrl+P` または `Ctrl+F` | `fuzzy_find_file` |
| ファイル内容の全文検索 (`fzf` + `rg`) | `Ctrl+G` または `F` (`Shift+F`) | `fuzzy_live_grep` |
| サブフォルダへ一発ジャンプ (`fzf`) | `Alt+C` または `f` | `fuzzy_jump_dir` |
| コピー (Yank) | `y` または `Ctrl+C` | `copy` |
| 切り取り (Cut) | `x` または `Ctrl+X` | `cut` |
| 貼り付け (Paste) | `p` または `Ctrl+V` | `paste` |
| ごみ箱へ削除 | `d` または `Delete` | `delete` |
| 完全削除 | `D` (`Shift+D`) または `Shift+Delete` | (`delete` + Shift) |
| 名前の変更 | `r` または `F2` | `rename` |
| 新規ファイル作成 | `a` または `Ctrl+N` | `new_file` |
| 新規フォルダ作成 | `A` (`Shift+A`) または `Ctrl+Shift+N` | `new_folder` |
| ZIPに圧縮 | `z` または `Ctrl+Alt+Z` | `zip_create` |
| ZIPを展開 | `Z` (`Shift+Z`) または `Ctrl+Alt+X` | `zip_extract` |
| 並び替えメニュー | `s` | `sort_menu` |
| 訪問履歴 | `Ctrl+Y` | `history` |
| ジャンプリスト | `Ctrl+J` | `history_jump_list` |
| ジャンプリストに追加 | `m` または `Ctrl+Shift+J` | `jump_add` |
| ツリー表示切替 | `t` または `Ctrl+Shift+B` | `toggle_tree` |
| 隠しファイル表示切替 | `.` または `Ctrl+H` | `toggle_hidden` |
| サイズ列の表示切替 | `Ctrl+Shift+S` | `toggle_size` |
| 更新日時列の表示切替 | `Ctrl+T` | `toggle_time` |
| アクションメニュー | `;` または `F9` | `action_menu` |
| SFTP 接続マネージャー | `Ctrl+S` | `connection_manager` |
| Windows Terminal 分割ペイン開閉 | `Ctrl+\` | `toggle_split_pane` |
| コンパニオンペイン ライブプレビュー切替 | `Alt+P` | `toggle_live_preview` |
| コンパニオンペインを下へスクロール | `Alt+J` | `pane_scroll_down` |
| コンパニオンペインを上へスクロール | `Alt+K` | `pane_scroll_up` |
| メニューバーを開く | `F10` または `Alt+F` / `Alt+E` / `Alt+V` / `Alt+G` | (固定) |
| 終了 (ディレクトリ移動せず終了) | `q` | `exit` |
| カレントディレクトリを変更して終了 (`cd on exit`) | `Ctrl+Q` | `exit_and_cd` |

更新日時列は `Ctrl+T`、または `View → Modified Column` で切り替えます。Windows Terminalでは既定で `Ctrl+Shift+T` が新しいタブを開く操作に使われるため、tuifには届きません。旧キーは端末が転送する場合の互換エイリアスとして残しています。カスタム設定がある場合は、Viewメニューに実際の主キーを表示します。

#### Windowsに近い基本操作と端末のキー割り当て

ファイル一覧では `Ctrl+C`（コピー）、`Ctrl+X`（切り取り）、`Ctrl+V`（貼り付け）、`Ctrl+A`（全選択）、`Delete`、`Shift+Delete`、`F2` が使えます。これらのためにtuifの設定を変更する必要はありません。`Ctrl+Z` による元に戻す操作には対応していません。

Windows Terminalがキーを先に処理するとtuifへ届きません。特に `Ctrl+V` が端末の「貼り付け」に割り当てられている場合、ファイル貼り付けには `p` を使えます。`Ctrl+C` も端末上にテキスト選択があると端末側が処理します。端末の設定を変えずに使う場合、`y`（コピー）・`x`（切り取り）・`p`（貼り付け）が確実です。

`Ctrl+C/V` をtuifへ渡したい場合は、Windows Terminalの「設定 → 操作」でこの2つの割り当てを解除します。JSONを編集する場合は、既存の `keybindings` 配列にある該当項目の `id` を次のように変更します（配列全体や他の設定を置き換えないでください）。

```json
{ "keys": "ctrl+c", "id": null },
{ "keys": "ctrl+v", "id": null }
```

これはWindows Terminal全体へ影響します。端末テキスト用の `Ctrl+Shift+C/V` が「コピー／貼り付け」に割り当てられていることも確認してください。詳細は[Microsoftのアクション設定](https://learn.microsoft.com/en-us/windows/terminal/customize-settings/actions)を参照してください。

#### 削除前の確認

確認画面は入力欄ではなく、対象件数・対象名（最大3件）・復元可否と `[ Delete ]` / `[ Cancel ]` ボタンを表示します。ごみ箱への移動は黄色、完全削除とリモート削除は赤色の枠で区別します。長い名前は表示幅に合わせて省略します。

`Tab`・矢印キーでボタンを選び、`Enter` またはボタンのクリックで実行します。従来どおり最初はDeleteが選択され、`Y` ですぐ実行、`Esc` / `N` でキャンセルできます。文字の入力は不要です。`confirm_delete = false` の場合は確認画面を表示しません。

Windowsではフォルダ全体を1件としてごみ箱へ移動します。使用中などで移動できない場合は失敗として件数と理由を表示します。別のアプリやターミナルでそのフォルダを使用している場合は、使用を終了してから再試行してください。

#### 時間のかかる処理の表示

削除・ごみ箱移動・リモート削除はバックグラウンドで実行します。200ms以上かかる場合は、下端のステータス行に `| Deleting...`、`/ Deleting...` のような動作中表示が出ます。ごみ箱移動は `Moving to Trash...`、リモート削除は `Deleting remote items...` と表示します。完了すると成功・失敗件数を表示して一覧を更新します。削除中はキー・マウスによる追加操作を受け付けません（`Esc` による中断、`q` による終了も無効です）。開始前の確認画面では従来どおり `Esc` でキャンセルできます。

ZIP圧縮・展開も同じ方式で実行し、`Compressing ZIP...` または `Extracting ZIP...` と回転する記号を表示します。処理中の追加操作・中断・終了は受け付けず、処理が終わると選択を保持して一覧を更新し、結果またはエラーを表示します。ZIPファイル名・展開先の入力画面では、開始前に `Esc` でキャンセルできます。短時間で終わる処理では動作中表示を出しません。

コピー・移動も同じ表示を使用します。こちらは `Esc` で中断を要求できます。詳細は[ファイル転送の動作中表示と中断](#75-ファイル転送の動作中表示と中断)を参照してください。

### 3.2 マウス操作 (Windows エクスプローラー互換)

| 場所 | マウス操作 | 動作 |
|---|---|---|
| **ファイル一覧 (`Files`)** | 左クリック | クリックした項目にカーソル移動（他の複数選択は解除） |
| **Drives / Tree と Files の境界線** | 左ボタンを押したまま左右へドラッグ | ツリーの幅を画面幅の10〜50％で変更。ボタンを離すと保存（ドラッグ中の `Esc` で取り消し） |
| **ファイル一覧 (`Files`)** | `Ctrl` + 左クリック | クリックした項目の選択状態をトグル（複数選択） |
| **ファイル一覧 (`Files`)** | `Shift` + 左クリック | 直前のカーソル位置からクリック位置までを範囲選択 |
| **ファイル一覧 (`Files`)** | ダブルクリック | フォルダへ移動 / ファイルを内蔵ビューアで開く |
| **ファイル一覧 (`Files`)** | 右クリック | 対象項目にフォーカスを合わせ、**アクションメニュー**（開く・既定のアプリで開く・スクリプト実行・コピー・切り取り・貼り付け・リネーム・削除・ZIP圧縮/展開・プロパティ・外部CUI/GUIアプリ起動）を表示 |
| **ファイル一覧 / ツリー / ビューア** | マウスホイール上下 | カーソル移動 / スクロール |
| **ドライブ・ツリー (`Drives / Tree`)** | `▸` / `▾` を左クリック | フォルダの展開・折畳を切り替え |
| **ドライブ・ツリー (`Drives / Tree`)** | フォルダ名を左クリック | そのフォルダを開く（ダブルクリックで展開・折畳も切替） |
| **ドライブ・ツリー (`Drives / Tree`)** | 右クリック | 対象ツリーフォルダにフォーカスを合わせ、**アクションメニュー**を表示（Files でディレクトリを右クリックしたときと同じ挙動） |
| **リモートツリー (`☁ [SFTP] ...`)** | 左クリック / 右クリック | ローカルツリーと全く同じ操作でリモートフォルダの開閉・展開・アクションメニュー起動が可能 |
| **メニューバー / パスバー** | 左クリック | 各メニュー (`File` / `Edit` / `View` / `Go`) の展開、またはパス直接入力欄を開く |
| **ポップアップメニュー内** | マウスホバー / 左クリック | 項目のハイライト移動 / クリックした機能を実行（枠外クリックで閉じる） |

ドラッグで変更した幅は `ui-state.toml` に保存され、次回起動時にも復元されます。保存済みの幅は `config.toml` の `[layout].tree_width_percent` より優先されます。ツリー非表示時やダイアログ表示中は境界を変更しません。

### 3.3 Windows エクスプローラーとのクリップボード連携 (コピー＆ペースト)

`tuif` は Windows 標準のファイル転送クリップボード形式（`CF_HDROP` および `Preferred DropEffect`）にネイティブ対応しています。Windows エクスプローラーやデスクトップとの間で、シームレスにファイルのコピー・切り取り・貼り付けを行えます。

#### 1. エクスプローラー → `tuif` への貼り付け
1. Windows エクスプローラーやデスクトップで任意のファイルまたはフォルダを選択し、`Ctrl+C`（コピー）または `Ctrl+X`（切り取り）を押します。
2. `tuif` 画面で貼り付け先のフォルダに移動し、`p`（または `Ctrl+V`）を押します。
3. コピーまたは移動（切り取り時）がバックグラウンドで安全に実行されます。
   - **競合処理**: 貼り付け先に同名ファイルが存在する場合、tuif 標準の衝突解決ダイアログ（上書き / スキップ / 全て上書き / キャンセル）が表示されます。
   - **動作中表示**: 200ms以上かかる転送では、下端に回転記号と `Copying...` / `Moving...` を表示します。`Esc` で中断を要求できます。
   - **切り取り完了後の保護**: 移動が全件正常に完了すると、二重移動を防ぐため OS クリップボードは自動的にクリアされます。

#### 2. `tuif` → エクスプローラーへの貼り付け
1. `tuif` 上でファイルまたはフォルダにカーソルを合わせるか、`Space` キーで複数選択します。
2. `y`（または `Ctrl+C`）でコピー（Yank）、または `x`（または `Ctrl+X`）で切り取り（Cut）を実行します。
   - 内部クリップボードの更新と同時に、Windows OS クリップボードへも自動的に出力されます。
3. Windows エクスプローラーまたはデスクトップの任意のフォルダで `Ctrl+V` を押すと、tuif で選択したファイル群が貼り付けられます。

> [!NOTE]
> - SFTP リモートセッション上のファイルはローカルパスを持たないため、OS クリップボードではなく `tuif` 内部クリップボードで管理されます（エクスプローラー側での不正パスエラーを防止）。
> - エクスプローラーでコピーしたローカルファイルを `tuif` 上の SFTP ディレクトリで `p` 貼り付けすると、自動的に SFTP アップロードとして処理されます。

---

## 4. 内蔵ビューア (テキスト・ソースコード・Markdown・画像)

ファイル一覧でテキストファイル、Markdown ファイル、または画像ファイルにカーソルを合わせて `Enter` を押すと、フルスクリーンの内蔵ビューアが開きます（Windows Terminal 分割ペイン接続中は右ペインへ表示）。テキスト系は UTF-8 / UTF-16LE / UTF-16BE / Shift_JIS を自動判別します。

- **シンタックスハイライト (`bat` 連携)**: `bat` がインストールされている場合、言語に応じたシンタックスハイライトおよび行番号付きで表示されます。
- **Markdown プレビュー (`leaf` 連携)**: `.md` / `.markdown` ファイルを開いた場合、既定で `leaf --inline` による整形済み Markdown プレビュー (`Viewer [Preview: leaf]`) が表示されます。ビューア内で `p` または `Tab`（または `m`）を押すと、`bat` による生テキスト表示 (`Viewer [Raw: bat]`) と即座に切り替えられます。

### 4.1 内蔵ビューア内のキー操作

| 操作 | キー |
|---|---|
| 1行スクロール (下 / 上) | `j` / `k` または `↓` / `↑` |
| ページスクロール (下 / 上) | `Ctrl+D` / `Ctrl+U` または `PageDown` / `PageUp` |
| 先頭 / 末尾へ移動 | `g` (または `Home`) / `G` (または `End`) |
| 水平スクロール (左 / 右) | `h` / `l` または `←` / `→` |
| **ファイル内検索** (プロンプト表示) | `/` または `Ctrl+F` |
| **次のマッチへ移動** (順方向) | `n` |
| **前のマッチへ移動** (逆方向) | `N` |
| 検索ハイライト解除 / ビューア終了 | `Esc` (検索時は解除、非検索時は終了) または `q` |
| Markdown プレビュー ⇔ Raw 表示切替 (`.md` ファイルのみ) | `p` または `Tab` または `m` |

### 4.2 ビューア内検索の使い方

1. ビューア表示中に `/`（または `Ctrl+F`）を押すと、画面最下部に `/検索ワード█` の入力プロンプトが現れます。
2. キーワードを入力して `Enter` を押すと検索が実行され、最初のマッチ行へスクロールジャンプします（`Esc` でキャンセル）。
3. タイトルバーに `[Match 1/5 for "keyword"]` のように現在位置と全マッチ件数が表示されます。
4. 行番号欄にはマッチ行インジケータ（通常マッチ `●`、現在フォーカス中のマッチ `▶`）が表示されます。
5. `n` で次のマッチ行、`N` で前のマッチ行へ素早くジャンプできます。
6. `Esc` を1回押すと検索状態がクリアされ、再度 `Esc` または `q` を押すとビューアを閉じます。

### 4.3 画像ビューア (`chafa` 連携)

`chafa.exe` が導入されている環境では（導入手順は [1.1 画像表示用ツール `chafa` の導入手順](#11-画像表示用ツール-chafa-の導入手順) を参照）、画像ファイル上で `Enter` を押すだけでターミナル内に画像を表示できます。

- **対応フォーマット**: `png`, `jpg`, `jpeg`, `bmp`, `gif`, `webp`, `ico`, `tif`, `tiff`, `svg`, `svgz`, `avif`, `heic`, `heif`
- **自動プロトコル選択**: Windows Terminal では写真画質の **Sixel (`chafa:sixels`)**、その他の端末では **Symbols (`chafa:symbols`)** を自動選択します。
- **WT 分割ペイン・ライブプレビュー連携**: `Ctrl+\` / `tuif --split` / `tfp` でコンパニオンペインを接続している場合は右ペインに画像が表示されます。**`Alt+P`** でライブプレビューを ON にすると、左ペインでカーソルを動かすだけで画像も次々と自動切替されます。
- **リサイズ追従・SFTP 対応**: ウィンドウや分割ペインの幅を変更すると自動で再フィットします。SFTP リモート上の画像も一時フォルダ経由でそのまま表示できます。
- **サイズ上限**: 既定で **50 MiB** を超える画像は読み込みをスキップします（`[viewer] max_image_mb` で 1〜512 MiB の範囲で変更可能）。

#### 画像ビューア内のキー操作

| 操作 | キー |
|---|---|
| Sixel（写真画質） ⇔ Symbols（文字アート）表示切替 | `m` |
| Windows の既定アプリ（フォト等）で開く | `o` |
| 画像ビューアを閉じる | `Esc` / `q` / 右クリック |

---

## 5. 外部 CUI / GUI ツール連携

右クリックのアクションメニューやショートカットキーから外部ツールをワンタッチで起動できます。

### 5.1 登録済みツール一覧

- **`[CUI]` ツール**: 起動時に TUI を一時サスペンドしてターミナルを引き渡し、ツール終了後に元の `tuif` 画面へ自動復帰します。
- **`[GUI]` ツール**: `tuif` の画面を維持したままバックグラウンド（非ブロッキング）で別ウィンドウとして即座に起動します。

| 種類 | ツール名 | 既定ショートカット | 起動コマンドと引数 |
|---|---|---|---|
| `[CUI]` | **Open PowerShell Here** | `Ctrl+Alt+C` | `pwsh.exe -NoLogo -WorkingDirectory {dir}` |
| `[CUI]` | **Open in Neovim** | `Ctrl+Alt+V` | `nvim.exe {path}` |
| `[CUI]` | **Open in Microsoft Edit** | `Ctrl+Alt+M` | ファイル: `edit.exe {path}` / フォルダ: `edit.exe`（対象フォルダを作業ディレクトリとして起動） |
| `[CUI]` | **Git UI (lazygit)** | `Ctrl+Alt+G` | `lazygit.exe -p {dir}` |
| `[CUI]` | **View with bat** | `Ctrl+Alt+B` | `bat.exe --paging=always --color=always {path}` |
| `[GUI]` | **Open VSCode** | `Ctrl+Alt+O` | `Code.exe {path}` |
| `[GUI]` | **Open Explorer** | `Ctrl+Alt+E` | tuif の Files に表示中のローカルフォルダを開く（選択項目やフォーカス中のペインに依存しません） |

#### Windows の既定のアプリで開く (`o` / `Shift+Enter`)

`Open in tuif`（`Enter`）はファイルをtuif内蔵ビューアで開き、フォルダへはtuif内で移動します。

右クリックのアクションメニュー（**`Open with Windows Default App`**）、メニューバーの **`File (Alt+F)` → `Open with Windows Default App`**、またはショートカットキー `o` / `Shift+Enter` で、選択中の項目を **Windows に関連付けられた既定のアプリ** で開きます（エクスプローラーでのダブルクリックと同じ動作）。

- **ファイル**: 拡張子に関連付けられたアプリ（例: `.pdf` → PDF ビューア、`.xlsx` → Excel、`.png` → フォト）で開きます。関連付けが無い場合は「プログラムから開く」ダイアログが表示されます。
- **フォルダ**: エクスプローラーでそのフォルダを開きます（ツリーペインで選択中のフォルダも対象）。
- **リモート (SFTP) ファイル**: 一時フォルダ (`%TEMP%\tuif-remote\<プロファイルID>\`) へダウンロードしてから既定のアプリで開きます（編集内容はサーバーへ自動アップロードされません）。リモートフォルダは対象外です。
- `tuif` の画面は維持されたまま、アプリは別ウィンドウで非ブロッキング起動します。

#### ファイル・フォルダのプロパティ編集 (`i`)

ローカルの単一ファイルまたはフォルダにカーソルを合わせて `i`（または右クリック / `;` のアクションメニューから **`Properties... (i)`**、メニューバー **`File (Alt+F)` → `Properties... (i)`**）を実行すると、プロパティ編集画面が開きます（ツリーペインで選択中のローカルフォルダも対象）。

- **既定 (`[properties] tool = "shell"`)**: Windows 標準のプロパティダイアログを独立したバックグラウンドヘルパー経由で開きます（属性 `読み取り専用` / `隠し` / ブロック解除 `Zone.Identifier`・セキュリティ/NTFS 権限・詳細/EXIF 情報・フォルダアイコン等に対応）。`tuif` の操作をブロックせず、`tuif` を終了してもプロパティ画面は開いたまま維持されます。
- **複数選択時の安全ガード**: 誤編集を防ぐため、2 件以上が選択されている状態で `i` を押した場合は起動せず、ステータスバーに単一項目のみ対応のメッセージを表示して中断します（1 件だけ選択されている場合はその 1 件を対象にします）。
- **外部プロパティツールへの差し替え (`tool = "custom"`)**: タイムスタンプ編集などを行いたい場合は、`config.toml` の `[properties]` で任意の外部ツール（例: NirSoft `BulkFileChanger`）を指定できます（`{path}`・`{dir}` プレースホルダー対応、`custom_is_gui = false` なら CUI/TUI ツールとして起動・WT 分割ペイン連携にも対応）。
  ```toml
  [properties]
  tool = "custom"
  custom_program = "C:\\Tools\\BulkFileChanger\\BulkFileChanger.exe"
  custom_args = ["{path}"]
  custom_is_gui = true
  ```
- **SFTP リモート項目**: ローカルのファイル・フォルダのみ対象です。

#### スクリプト実行 — `.ps1` / `.bat` / `.cmd` / `.py` (`e`)

ローカルの PowerShell スクリプト（`.ps1`）、バッチファイル（`.bat` / `.cmd`）、Python スクリプト（`.py`）にカーソルを合わせて `e`（または右クリック / `;` のアクションメニューから **`Run Script... (e)`**、メニューバー **`File (Alt+F)` → `Run Script...`**）を実行すると、権限選択ポップアップが開きます（`Enter` は従来通り内蔵ビューアで中身を閲覧します）。

- **`1. Run as User (Standard)`（非管理者）**: `tuif` を一時停止して**現在のターミナル内で直接実行**します。終了後は終了コードを表示して一時停止し、`Enter` で `tuif` に戻ります（`.ps1` は `-NoProfile -ExecutionPolicy Bypass` 付きで実行されます）。
- **`2. Run as Administrator (UAC)`（管理者権限）**: Windows の UAC 確認後に**新しい管理者ウィンドウ**でスクリプトのフォルダをカレントディレクトリとして実行し、終了後に結果を確認できるよう一時停止します。
- ポップアップ内では `j`/`k`（`↑`/`↓`）＋`Enter`、またはショートカットキー `1`/`u`（非管理者）・`2`/`a`（管理者）・クリックで即座に実行できます。

Python は PATH 上の `python.exe`（有効化済み仮想環境を含む）を優先し、見つからない場合は Windows の Python ランチャー `py.exe -3` を使用します。両方が見つからない場合はステータスバーにエラーを表示します。管理者実行では昇格前に解決した実行ファイルを使い、スクリプトのあるフォルダで実行します。必要なパッケージは、その Python 環境にインストールしてください。

#### Windows Terminal 分割ペイン連携 (`Ctrl+\` / `--split` / `tfp`)

Windows Terminal 上で `tuif` を使用している場合、コンパニオンペインを隣（既定は右ペイン）に接続して、**ビューア・CUI エディタ・非管理者スクリプト実行結果**を別ペインに統合表示できます。

- **接続方法（3パターン）**:
  1. **操作中に開閉する（基本）**: `tuif` 内で **`Ctrl+\`** を押すと右ペインが自動作成され、フォーカスは左の `tuif` に戻ります。再度 **`Ctrl+\`** を押すか `tuif` を終了すると右ペインも自動で閉じます。
  2. **起動時から分割する**: `tuif --split`（または `tf --split`）で起動します。
  3. **すでに分割済みの右ペインを接続する**: 左ペインで `tuif` を起動した状態で、右ペインで **`tfp`**（または `tuif --pane`）を実行すると自動接続されます。
- **接続中の動作**:
  - **内蔵ビューア (`Enter`)**: 右ペインにテキスト・Markdown（`leaf` / `bat`）および画像（`chafa` による Sixel 写真画質 / Symbols、`png`/`jpg`/`webp`/`gif`/`bmp`/`svg`/`avif`/`heic` 等）を表示します（フォーカスは左ペインのまま維持）。左ペインから **`Alt+J` / `Alt+K`** で右ペインを直接スクロールでき、**`Alt+P`** でカーソル移動に連動したライブプレビュー（テキスト・画像両対応）を ON/OFF できます。画像表示中は `m` で Sixel ⇔ Symbols を切替可能です。
  - **CUI エディタ / シェル (`Ctrl+Alt+V` `nvim`、`Ctrl+Alt+M` `edit`、`Ctrl+Alt+C` `pwsh` 等)**: 右ペインで起動して自動で右ペインへフォーカス移動し、終了すると自動で左の `tuif` へフォーカスが戻ります（編集中は左からのビューア要求で強制終了されないよう保護されます）。
  - **スクリプト実行 (`e` → 非管理者)**: `.ps1` / `.bat` / `.cmd` / `.py` の標準出力・標準エラーを右ペインへリアルタイム表示し、終了後もスクロール可能なログとして保持します（管理者 UAC は Windows の仕様上、別ウィンドウで起動します）。
  - **テーマ・プロファイル同期**: 右ペインには `config.toml` のテーマ設定および現在の Windows Terminal プロファイル（`WT_PROFILE_ID`）が引き継がれます。
  - **完全自動化したい場合**: `config.toml` の `[pane]` で `mode = "auto"` を設定すると、横幅が `min_auto_split_width`（既定 120 桁）以上の Windows Terminal では初回操作時に自動で右ペインが開きます。

#### 高速ファイル移動・コピー（ネイティブ並列 ＋ `robocopy` / `FastCopy`）

ローカル間のコピー・移動（`y`/`x` → `p`）は、既定設定（`[transfer] backend = "auto"`）のまま自動で高速化されます。

- **通常規模（500 ファイル未満 かつ 512 MiB 未満）**: 内蔵の **`native`** エンジン（8 スレッド並列 ＋ 16 MiB 以上は Win32 `CopyFileExW` の非バッファ I/O）で動作し、ステータスバーにファイル数・転送済み容量・速度（MiB/s）を表示します。同名ファイルの衝突確認ダイアログや `Esc` による巨大ファイル転送途中の即時キャンセルに対応しています。
- **大規模転送（500 ファイル以上 または 512 MiB 以上）**: 自動的に外部バックエンド（既定は Windows 標準の **`robocopy`** `/MT` + `/J`）へ切り替わり、大量ファイルや巨大フォルダを一括高速転送します。`config.toml` の `[transfer]` で `auto_external_backend = "fastcopy"`（または `backend = "fastcopy"`）とすれば **FastCopy**（`fcp.exe` / `FastCopy.exe`）にも切り替え可能です（未導入環境では自動で `native` へフォールバック）。
- **同一ドライブ内の移動**: ファイル数や容量にかかわらず、最優先で O(1) の `fs::rename` を実行します。

### 5.2 `fzf` + `ripgrep` による高速ファジー検索・全文検索

現在開いているローカルフォルダ（またはツリーで選択中のローカルフォルダ）を起点に、`fzf`、`ripgrep` (`rg`)、`bat` を組み合わせた3種類のインタラクティブ検索を実行できます（メニューバーの **`Go (Alt+G)`** からも実行可能）。

| 機能 | ショートカット | 動作内容 | `Enter` 確定時の挙動 |
|---|---|---|---|
| **① 再帰的ファイル名ファジー検索** (`Fuzzy Find File`) | `Ctrl+P` または `Ctrl+F` | `rg --files` で配下の全ファイルを高速列挙し、右側ペインに `bat` によるシンタックスハイライト付きプレビューを表示しながら `fzf` でファジー絞り込みます。 | 選択したファイルが存在するフォルダへ移動し、**そのファイルにカーソルを合わせます**。 |
| **② ファイル内容の全文検索** (`Fuzzy Live Grep`) | `Ctrl+G` または `F` (`Shift+F`) | `rg --line-number` で配下の全ファイルの中身を検索し、右側ペインで `bat --highlight-line` により該当行をハイライト表示しながら絞り込みます。 | 選択した該当行のファイルが存在するフォルダへ移動し、**そのファイルにカーソルを合わせます**（ステータスバーに該当行番号も表示）。 |
| **③ サブフォルダへの一発ジャンプ** (`Fuzzy Jump Folder`) | `Alt+C` または `f` | 配下のサブディレクトリを再帰列挙し、`fzf` で目的のサブフォルダを絞り込みます。 | 選択したサブフォルダへ直接移動します。 |

- **隠しファイル設定との連動**: `tuif` 側で隠しファイル表示（`.` / `Ctrl+H`）を ON にしている場合は、`--hidden` 相当で隠しファイル・隠しフォルダも検索対象に含まれます（`.git` は常に除外）。

### 5.3 外部アプリのカスタマイズ (`config.toml`)

`%APPDATA%\tuif\config.toml` に `[[external_apps]]` セクションを追加・編集することで、任意のツールを追加・変更できます。

- 組み込みツールと同じ `name`（大文字小文字は区別しません。例: `"Open VSCode"`）を指定すると、その組み込みツールを置き換えます。それ以外は一覧の末尾に追加されます。
- `name` と `program` は必須です。足りない項目がある場合や `key_chord` の書式が正しくない場合は、起動時にステータスバーへ通知します（`key_chord` が不正なときは、ショートカットなしでアクションメニューから実行できます）。
- `args_for_file`（省略可）: ファイルを選択しているときだけ `args` の代わりに使う引数です。

```toml
# 例: GUI テキストエディタ (notepad++) を追加
[[external_apps]]
name = "Notepad++"
program = "notepad++.exe"
args = ["{path}"]
key_chord = "Ctrl+Alt+N"
is_gui = true

# 例: Python スクリプト実行
[[external_apps]]
name = "Run Python"
program = "python.exe"
args = ["{path}"]
key_chord = "Ctrl+Alt+P"
is_gui = false
```

- **置換プレースホルダー**:
  - `{path}`: 選択中項目のフルパス（フォルダ選択時はフォルダパス）
  - `{dir}`: 現在表示中のフォルダパス
- **`is_gui`**:
  - `true`: バックグラウンドで非ブロッキング起動（`tuif` の画面を保持）
  - `false`: TUI をサスペンドしてフォアグラウンド実行（終了後に自動復帰）

---

## 6. 【オプション】PowerShell カレントディレクトリ追従の設定方法と使い方 (`cd on exit`)

本機能は **必須の設定ではありません**。通常、`tuif`（または `tuif.exe`）を直接起動して使用する分には設定不要です。

Windows OS の仕組み上、実行中の子プロセス（`.exe`）が親プロセス（呼び出し元の PowerShell）のカレントディレクトリを直接書き換えることはできません。  
そのため、「**`tuif` でフォルダーを巡回したあと、`Ctrl+Q` で終了した時だけ PowerShell 側のカレントディレクトリもそのフォルダーへ移動させたい**」という場合のみ、以下のシェル関数を設定します。

### 6.1 設定方法 (PowerShell `$PROFILE`)

PowerShell のプロファイルファイル（`$PROFILE`）に以下の関数とエイリアスを追記します。

```powershell
# tuif: cd on exit ラッパー関数
function Invoke-Tuif {
    $tmp = [System.IO.Path]::GetTempFileName()
    try {
        # tuif を終了時パス受取用の一時ファイル指定付きで呼び出し
        tuif --choosedir $tmp @args

        # Ctrl+Q で終了した場合のみ一時ファイルにパスが書き込まれる
        if (Test-Path $tmp) {
            $cwd = Get-Content -LiteralPath $tmp -Raw -Encoding UTF8
            if (-not [string]::IsNullOrWhiteSpace($cwd) -and (Test-Path $cwd.Trim())) {
                Set-Location -LiteralPath $cwd.Trim()
            }
        }
    } finally {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    }
}

# 短縮エイリアス 'tf' を登録
Set-Alias -Name tf -Value Invoke-Tuif
```

> **設定の反映**:
> 追記後、PowerShell を再起動するか、`. $PROFILE` を実行して設定を再読み込みしてください。

---

### 6.2 使い方

設定後は、PowerShell 上で **`tf`** コマンドを使って起動します。

```powershell
# カレントディレクトリで開く
tf

# 指定したフォルダーを開く
tf C:\Users\username\Projects
```

#### 終了キーに応じた挙動の違い:
| 終了操作 | キー | 動作 |
|---|---|---|
| **通常の終了** | **`q`**（またはメニューバーの `File` → `Exit`） | **起動元のフォルダーのまま**終了します（PowerShell のカレントディレクトリは変わりません）。 |
| **フォルダー移動して終了** | **`Ctrl+Q`**（またはメニューバーの `File` → `Exit & Cd`） | **`tuif` で現在開いているフォルダーへ PowerShell のカレントディレクトリを移動して終了**します。 |

---

## 7. SFTP リモート接続・ファイル管理 (WinSCP ライク機能)

`tuif` は、Linux サーバーなどのリモートホストと SFTP 経由で直接接続し、既存の使い慣れたキーバインド・UI のままファイル転送や遠隔ファイル操作が行える機能を備えています。

### 7.1 接続プロファイル管理 (`Ctrl+S`)

`Ctrl+S` を押すか、メニューバーの **`Go (Alt+G)` -> `SFTP Connections...`** を選択すると、**SFTP 接続マネージャー**が開きます。

| キー | 動作 |
|---|---|
| `j` / `k` (または `↓` / `↑`) | プロファイルの選択 |
| `a` または `n` | 新規プロファイルの追加 |
| `e` | 選択中プロファイルの編集 |
| `d` | 選択中プロファイルの削除 (Windows 資格情報マネージャーのパスワードも同時に削除) |
| `Enter` | 選択中プロファイルへ接続 |
| `Esc` または `q` | 接続マネージャーを閉じる |

#### プロファイル設定項目
- **Profile Name**: 一覧やツリーに表示する任意の表示名 (例: `Ubuntu VM`)
- **Host / IP**: 接続先サーバーのホスト名または IP アドレス
- **Port**: SSH/SFTP ポート番号（空欄のまま保存すると `22`。変更するときは `Backspace` で消してから入力）
- **Username**: ログインユーザー名
- **Password**: ログインパスワード (手入力。保存しない場合は空欄で接続時にプロンプト入力)
- **Save Password**: Windows 資格情報マネージャー (`Windows Credential Manager`) にパスワードを暗号化保存するかどうかの切り替え (`Space` キーでトグル)
- **Initial Dir**: 接続時に開く初期ディレクトリ (空欄時はサーバーのホームディレクトリ)

---

### 7.2 ホスト鍵の確認 (TOFU: Trust on First Use)

初めて接続するサーバーの場合、ホスト鍵の SHA256 フィンガープリント確認ダイアログが表示されます。
`y` または `Enter` を押すと、`%APPDATA%\tuif\known_hosts.toml` に安全に登録され、次回以降の接続時に自動検証されます（未知の鍵変更時は警告ブロックされます）。

---

### 7.3 Drives / Tree ペインでのリモートツリー表示

接続が完了すると、左側の **`Drives / Tree`** ペインに `☁ [SFTP] <プロファイル名>` のリモートツリーノードが追加されます。
- `l` キーまたはマウスクリックで展開・折畳が可能で、サーバー上のディレクトリ階層をローカルドライブと同様にシームレスに行き来できます。
- パスバーには `sftp://<user>@<host>/<path>` 形式でリモートパスが表示されます。

---

### 7.4 ローカル ⇔ リモート間のファイル転送・遠隔操作

ローカル同士のファイル操作と全く同じ操作感で、シームレスなファイル転送や遠隔ファイル管理が行えます。

- **アップロード (Local → Remote)**: ローカル側でファイルやフォルダを選択して `y` (コピー) または `x` (切り取り) を押し、リモートディレクトリに移動して `p` (貼り付け) を押します。
- **ダウンロード (Remote → Local)**: リモート側でファイルやフォルダを選択して `y` (コピー) または `x` (切り取り) を押し、ローカルフォルダへ移動して `p` (貼り付け) を押します。
- **リモート上でのファイル操作**:
  - `a` (`Ctrl+N`): リモート上に新規ファイルを作成
  - `A` (`Ctrl+Shift+N`): リモート上に新規フォルダを作成
  - `r` (`F2`): リモートファイル・フォルダの名前変更
  - `d` (`Delete`): リモートファイル・フォルダの削除
- **リモートファイルの内蔵ビューア表示**: リモート上のテキストファイルや Markdown ファイルで `Enter` を押すと、一時フォルダへ自動ダウンロードされ、シンタックスハイライト付き内蔵ビューア（または `leaf` による Markdown プレビュー）で即座に閲覧できます。

---

### 7.5 ファイル転送の動作中表示と中断

コピー・移動、アップロード・ダウンロード、リモート間のコピー・移動は、削除やZIPと同じ下端の簡易表示を使用します。

```text
 | Copying...
 / Moving...
```

- 200ms以上かかる場合だけ表示し、記号を約150ms間隔で切り替えます。短時間で終われば表示しません。
- 件数・バイト数・進捗率・残り時間の表示や、中央の進捗ウィンドウはありません。動作中表示のための事前スキャンも行いません。
- 処理中は追加のファイル操作・移動・終了を受け付けません。画面の再描画・サイズ変更は継続します。
- **`Esc` による中断要求**: `Cancelling...` を表示し、処理側が中断可能な区切りに到達すると終了します。ローカルでは現在のファイル・フォルダの処理が終わるまで待つことがあります。既に完了したコピー・移動を巻き戻す機能ではありません。
- 上書き確認が必要な場合だけ、従来の衝突確認ダイアログを即座に表示します。確認待ちの間は `Waiting for confirmation...` と表示します。
- 完了・失敗・中断後は結果を表示して一覧を更新し、通常操作へ戻ります。移動が全件成功した場合に切り取り情報を解除する既存の方針も維持します。

---

コピー・移動の結果にはスキップ件数も表示します。スキップした移動元とCutクリップボードは保持します。SFTPで一部のファイルをSkipしたフォルダは、未転送ファイルの保護のため元フォルダ全体を残します。移動元の削除に失敗した場合も、移動成功には含めません。

転送先ファイルは一時ファイルへの書き込みを完了してから確定します。SFTPで上書き確定に失敗した場合は元の転送先を復元します。通信断などで復元もできない場合は、元データの退避場所をエラーに表示します。同一サーバー内のフォルダ・リンクの上書き移動と、リンクのコピーは安全のためエラーにします。

ZIP作成では既存の出力ファイルを上書きしません。同名のZIPがある場合は別名を指定してください。操作全体の巻き戻しは行わないため、途中で失敗・中断した場合は既に完了した項目が残ります。

### 7.6 同名ファイルの衝突確認ダイアログ (衝突解決)

ファイル転送（ローカル ⇔ リモート、ローカル同士、リモート間）の実行時、転送先に同名のファイルが既に存在する場合、確認ダイアログがポップアップ表示されます。

```text
┌ Confirm File Replace ─────────────────────────────────────────────┐
│ Destination file already exists:                                   │
│   important_report.pdf                                            │
│                                                                   │
│  [ Overwrite(o) ]  Skip(s)   OverwriteAll(a)   SkipAll(k)   Cancel(Esc) │
│ Left/Right/Tab: Select | Enter: Confirm | o/s/a/k/Esc: Quick key  │
└───────────────────────────────────────────────────────────────────┘
```

#### 選択可能なアクション
- **`Overwrite (o)`**: 対象のファイルを上書きします。
- **`Skip (s)`**: 対象のファイルの転送をスキップし、次のファイルへ進みます。
- **`Overwrite All (a)`**: 以降に重複する同名ファイルも含め、すべて確認なしで上書きします。
- **`Skip All (k)`**: 以降に重複する同名ファイルも含め、すべて確認なしでスキップします。
- **`Cancel (Esc)`**: 転送操作全体を中止します。

#### 操作キー
- `←` / `→` または `Tab` / `Shift+Tab`: ボタンのフォーカス移動
- `Enter`: 選択中のアクションを実行
- `o` / `s` / `a` / `k` / `Esc` (または `c`): ショートカットキーによる即時決定

---

## 8. トラブルシューティング / FAQ

### Q. SFTP 接続時に `Authentication failed` になる
- ユーザー名およびパスワードが正しいか確認してください。
- 接続先サーバーの SSH 設定 (`/etc/ssh/sshd_config`) で、パスワード認証 (`PasswordAuthentication yes`) またはキーボードインタラクティブ認証が許可されているか確認してください。
- 接続先で SFTP サブシステム (`Subsystem sftp /usr/lib/openssh/sftp-server`) が有効になっているか確認してください。

### Q. 保存したパスワードを削除・リセットしたい
- `Ctrl+S` で接続マネージャーを開き、対象プロファイルで `e` を押してパスワード欄を空にして保存するか、Windows のスタートメニューから「**資格情報マネージャー**」を開き、`Windows 資格情報` の一覧から `tuif-sftp:<プロファイルID>` を削除してください。

### Q. サーバーの再インストール等で `HOST KEY MISMATCH` 警告が出る
- サーバーの鍵が更新された正当な理由がある場合は、`%APPDATA%\tuif\known_hosts.toml` をテキストエディタで開き、該当ホストのエントリを削除してから再接続してください（新しいホスト鍵の登録ダイアログが表示されます）。

### Q. 日本語を含むファイル名が文字化けする
- `tuif` は UTF-8 を標準として送受信を行います。Linux サーバー側のロケールが UTF-8（例: `ja_JP.UTF-8` や `C.UTF-8`）に設定されていることを推奨します。

### Q. 画像を開くと `chafa.exe not found` と表示される
- 画像表示には外部ツール `chafa` が必要です。PowerShell で `winget install hpjansson.Chafa`（または `scoop install chafa`）を実行したあと、**新しい Windows Terminal ウィンドウを開き直して** `tuif` を起動してください。
- 手動配置した `chafa.exe` を使う場合は、`tuif --config` で `[viewer]` に `chafa_path = "C:\\path\\to\\chafa.exe"` を指定してください。

### Q. 画像が崩れる／Sixel 非対応の端末を使っている
- 画像表示中に **`m`** キーを押すと、端末を選ばない 24-bit TrueColor の Symbols 表示へ切り替えられます。
- 常に Symbols 表示を使いたい場合は、`config.toml` に `[viewer]` の `image_protocol = "symbols"` を設定してください。

### Q. Windows Terminal の分割ペインが開かない／`Ctrl+\` が反応しない
- 分割ペイン連携は **Windows Terminal**（環境変数 `WT_SESSION` が存在する環境）専用です。従来の Windows コンソールや VS Code 内蔵ターミナルでは自動的に同一ペイン動作へフォールバックします。
- JIS キーボード等で `Ctrl+\` が押しにくい／端末側で横取りされる場合は、`tuif --config` の `[keymap]` で任意のキー（例: `toggle_split_pane = "F8"` や `"Alt+S"`）へ変更するか、`tuif --split` / 右ペインでの `tfp` をご利用ください。

---

## 9. テーマ・配色のカスタマイズ (`config.toml`)

`%APPDATA%\tuif\config.toml` を作成・編集することで、画面全体のカラーテーマプリセットや個別UI要素の配色を自由にカスタマイズできます。

### テーマプリセットの指定 (`[theme]`)

`preset` に組み込みのテーマ名を指定します。

```toml
[theme]
preset = "nord"
```

利用可能なプリセット:
- `"default"`: 標準のシアン・イエローベース
- `"nord"`: 落ち着いたブルー・アークティックトーン
- `"monokai"`: ハイコントラストなプログラミング向けテーマ
- `"catppuccin"`: パステルトーンのモダンテーマ (Mocha)
- `"solarized-dark"`: 目に優しいダークテーマ
- `"light"`: 明るい背景環境向けのライトテーマ

### 個別カラーのオーバーライド (`[colors]`)

プリセットをベースにしながら、特定要素の色のみを上書き変更できます。
指定可能な値は、標準カラー名（`"black"`, `"red"`, `"green"`, `"yellow"`, `"blue"`, `"magenta"`, `"cyan"`, `"gray"`, `"dark_gray"`, `"light_red"`, `"light_green"`, `"light_yellow"`, `"light_blue"`, `"light_magenta"`, `"light_cyan"`, `"white"`）、256色インデックス番号（`"0"`〜`"255"`）、または `#RRGGBB` / `#RGB` のHEXコードです。

```toml
[theme]
preset = "nord"

[colors]
bg = "#2E3440"                # 画面全体の背景色 ("none" または "reset" でターミナル背景透過)
border = "#88C0D0"            # アクティブペイン枠・モーダル枠
border_inactive = "#4C566A"   # 非アクティブペイン枠
cursor_fg = "#2E3440"         # カーソル行文字色
cursor_bg = "#88C0D0"         # カーソル行背景色
folder = "#81A1C1"            # ディレクトリ表示色
file = "#ECEFF4"              # 通常ファイル表示色
executable = "#A3BE8C"        # 実行可能ファイル (.exe, .bat, .cmd, .ps1)
selected = "#EBCB8B"          # 複数選択マーク・ハイライト色
status_bar_fg = "#E5E9F0"     # ステータスバー文字色
status_bar_bg = "#3B4252"     # ステータスバー背景色
menu_bar_active_fg = "#2E3440"# メニューバーアクティブ項目文字色
menu_bar_active_bg = "#88C0D0"# メニューバーアクティブ項目背景色
tree_current = "#88C0D0"      # ツリーペインでのカレントフォルダ表示色
tree_cursor = "#EBCB8B"       # ツリーペインのカーソル色
```

---

## 10. 動作オプション・レイアウト設定 (`config.toml`)

`config.toml` に `[general]` および `[layout]` セクションを追加することで、操作挙動や表示レイアウトを細かくカスタマイズできます。

```toml
# 基本動作・操作挙動
[general]
confirm_delete = true        # 削除・ごみ箱移動時に確認ダイアログを表示するか (default: true)
delete_to_trash = true       # 削除時にごみ箱へ送るか (false の場合は直接完全削除) (default: true)
dirs_first = false           # ソート時にフォルダを常にファイルより上に優先表示するか (default: false)
natural_sort = true          # 自然順ソート (file1, file2, file10) を使用するか (default: true)
scroll_offset = 2            # ツリーペイン等のスクロール余白行数 (default: 2)

# 画面レイアウト・表示
[layout]
tree_width_percent = 24      # Drives / Tree ペインの横幅の割合 (10〜50, default: 24)
min_col_width = 24           # マルチカラム一覧表示時の1列あたりの最小文字幅 (10〜80, default: 24)
time_format = "%Y/%m/%d %H:%M" # 更新日時の表示フォーマット (default: "%Y/%m/%d %H:%M")
icons = "nerd"               # アイコン表示形式: "nerd" (Nerd Font, 推奨), "unicode" (絵文字), "ascii" (記号), "none" (非表示)

# 高速ファイル転送 ([transfer])
[transfer]
backend = "auto"             # "auto" (既定: 閾値超えで外部へ自動切替), "native", "robocopy", "fastcopy"
threads = 8                  # native / robocopy(/MT) の並列スレッド数 (1〜32)
unbuffered_threshold_mb = 16 # このサイズ(MiB)以上は非バッファI/O (COPY_FILE_NO_BUFFERING / /J)
fsync_on_new_file = false    # 新規コピー時のファイル単位 sync_all()
auto_external_backend = "robocopy" # auto 時の外部切替先: "robocopy" | "fastcopy"
auto_threshold_files = 500   # auto 切替ファイル数閾値
auto_threshold_mb = 512      # auto 切替合計サイズ閾値 (MiB)
fastcopy_path = ""           # fcp.exe / FastCopy.exe の明示パス（空なら自動検出）

# Windows Terminal 分割ペイン連携 ([pane])
[pane]
mode = "manual"              # "manual" (既定: Ctrl+\ / --split / tfp), "auto" (初回操作で自動分割), "off"
direction = "vertical"       # "vertical" (左右) | "horizontal" (上下) | "auto"
size_percent = 55            # コンパニオンペインのサイズ割合 (20〜80)
min_auto_split_width = 120   # mode="auto" で自動分割を行う最小幅（桁数）
close_on_exit = true         # tuif 終了時にコンパニオンペインも自動クローズ
live_preview = false         # カーソル移動に連動した自動プレビュー (Alt+P で切替)
route_viewer = true          # Enter (内蔵ビューア) をコンパニオンペインに表示
route_editors = true         # CUI エディタ (nvim 等) をコンパニオンペインで起動（終了後フォーカス自動復帰）
route_scripts = true         # 非管理者スクリプト実行結果をコンパニオンペインに表示

# 画像ビューア ([viewer])
[viewer]
image_protocol = "auto"      # "auto" (WTではSixel、その他はSymbols), "sixel", "symbols", "off"
max_image_mb = 50            # 表示を許可する最大画像サイズ (MiB, 1〜512)
chafa_path = ""              # chafa.exe の明示パス（空なら PATH / WinGet / Scoop から自動検出）

# プロパティ編集 ([properties])
[properties]
tool = "shell"               # "shell" (既定: Windows 標準プロパティ), "custom" (任意の外部ツール)
custom_program = ""          # tool = "custom" 時に起動する実行ファイル名またはフルパス
custom_args = ["{path}"]     # 渡す引数テンプレート（{path}, {dir} が利用可能）
custom_is_gui = true         # true = 非ブロッキング GUI 起動, false = TUI サスペンド / WT 右ペイン起動
```

### 設定項目の詳細

- **`[properties]`（プロパティ編集）**:
  - `tool`: `"shell"`（既定：Windows 標準プロパティを独立プロセスで起動）または `"custom"`（任意の外部ツールを起動）。
  - `custom_program` / `custom_args` / `custom_is_gui`: `tool = "custom"` 時の実行ファイル・引数テンプレート（`{path}`, `{dir}`）・GUI/CUI 起動モード。

- **`[transfer]`（高速ファイル転送）**:
  - `backend`: `"auto"`（既定：通常は内蔵並列＋`CopyFileExW`、閾値超えで外部バックエンドへ自動切替）、`"native"`、`"robocopy"`、`"fastcopy"`。
  - `auto_external_backend`: `backend = "auto"` 時に切り替える外部ツール（`"robocopy"` 既定 / `"fastcopy"`）。
  - `threads` / `unbuffered_threshold_mb`: 並列スレッド数（1〜32）と非バッファ I/O を有効にするファイルサイズ閾値（MiB）。
- **`[pane]`（Windows Terminal 分割ペイン連携）**:
  - `mode`: `"manual"`（既定：`Ctrl+\` / `--split` / `tfp` 時のみ使用）、`"auto"`（初回操作で自動分割）、`"off"`。
  - `direction` / `size_percent`: 分割方向（`"vertical"` / `"horizontal"` / `"auto"`）とコンパニオンペインの面積比（20〜80%）。
  - `close_on_exit` / `live_preview`: `tuif` 終了時の自動クローズ設定と、`Alt+P` ライブプレビューの初期値。
- **`[viewer]`（画像ビューア）**:
  - `image_protocol`: `"auto"`（既定：WT では Sixel、それ以外は Symbols）、`"sixel"`、`"symbols"`、`"off"`。
  - `max_image_mb` / `chafa_path`: 読み込み上限サイズ（MiB）および `chafa.exe` の明示パス。

- **`icons`**:
  ファイル一覧およびツリーペインのアイコン表示形式を指定します。
  - `"nerd"`（推奨・デフォルト）: Nerd Font グリフ。ファイル形式・言語（Rust, Python, Markdown 等）ごとに固有アイコンと専用カラーで表示されます。
  - `"unicode"`: OS 標準絵文字（📁, 📄, 📦, 🖼️ 等）。Nerd Font がない環境でもカラー絵文字で識別できます。
  - `"ascii"`: 記号（`[/]`, `*`, `[Z]`, `-` 等）。
  - `"none"`: アイコンを表示せずファイル名のみを表示します。
- **`confirm_delete`**:
  `false` に設定すると、ファイルやフォルダを削除（`d` / `Delete`）する際に確認ダイアログを出さずに即座に実行します。
- **`delete_to_trash`**:
  `false` に設定すると、ごみ箱を経由せず直ちに完全削除します。
- **`dirs_first`**:
  `true` に設定すると、名前順やサイズ順、日付順ソート時にもディレクトリが常にファイルより上部にまとめて表示されます。
- **`natural_sort`**:
  `true` の場合、ファイル名に含まれる数字を数値として解釈し、`file2.txt` を `file10.txt` より前に並べます。
- **`tree_width_percent`**:
  ツリーペイン（Drives / Tree）の表示幅を全体の 10% 〜 50% の範囲で調整できます。
- **`min_col_width`**:
  ファイル一覧をマルチカラム表示する際、1カラムに確保する最小の幅文字数を設定します。幅を広げることで長いファイル名を省略せずに表示しやすくなります。
- **`time_format`**:
  日時の表示形式を自由に変更できます（例: `"%Y-%m-%d %H:%M"`, `"%m/%d %H:%M:%S"` など）。トークンとして `%Y`（西暦4桁）、`%m`（月2桁）、`%d`（日2桁）、`%H`（時2桁）、`%M`（分2桁）、`%S`（秒2桁）が利用できます。

---

## 11. キーマップのカスタマイズ (`[keymap]`)

`config.toml` の `[keymap]` セクション（または従来の `[input_keymap_custom]`）を編集することで、各アクションを実行するキー割り当てを自由にカスタマイズできます。

> **互換性**: 従来の `[input_keymap_custom]` セクションもそのまま有効です。両方が記述されている場合は `[keymap]` の設定が優先されます。

### 設定例

```toml
[keymap]
# 単一キーまたはカンマ区切りで複数のショートカットキーを割り当て可能
open = "Enter"
open_default = "o, Shift+Enter"
run_script = "e"
properties = "i"
go_parent = "Backspace, -"
exit = "q"
exit_and_cd = "Ctrl+q"
fuzzy_find_file = "Ctrl+P, Ctrl+F"
fuzzy_live_grep = "Ctrl+G, Shift+F"
fuzzy_jump_dir = "Alt+C, f"

# 直感的なエイリアス名やハイフン区切り記法も使用可能
quit = "q"                      # exit のエイリアス
exit-and-cd = "Ctrl-Q"          # ハイフン区切りや大文字小文字の揺れも許容
up = "k, Up"                    # move_up のエイリアス
down = "j, Down"                # move_down のエイリアス
zip = "z, Ctrl+Alt+Z"           # zip_create のエイリアス
unzip = "Z, Ctrl+Alt+X"         # zip_extract のエイリアス
```

### 柔軟なキー記法・エイリアス対応

- **修飾キー記法**:
  - `+` または `-` 区切りの両方に対応（例: `Ctrl+P`, `Ctrl-P`, `c-p`, `Control-P`, `Alt-C`, `a-c`, `Shift+Delete`, `s-delete` など）。
  - 大文字・小文字は問いません（`ctrl+p`, `CTRL+P`, `Ctrl+P` いずれも可）。
- **キー名エイリアス**:
  - `Enter` / `Return` / `ret`
  - `Backspace` / `bs`
  - `Space` / `spc`
  - `PageUp` / `pgup` / `PageDown` / `pgdn`
  - `Minus` / `-` / `hyphen`
  - `,` や `+` も単体キーとして指定可能
- **アクションIDの柔軟性**:
  - スネークケース（`exit_and_cd`）、ケバブケース（`exit-and-cd`）、大文字小文字混在に対応。
  - 主要な短縮エイリアスに対応（`quit` → `exit`, `up` → `move_up`, `down` → `move_down`, `left` → `move_left`, `right` → `move_right`, `zip` → `zip_create`, `unzip` → `zip_extract`, `props` / `prop` / `info` → `properties` など）。
  - 利用可能なアクションIDの完全なリストは [3.1 既定のキー割り当て (Vim-like)](#31-既定のキー割り当て-vim-like) を参照してください。

---

## 12. 設定ファイル (`config.toml`) の完全サンプル

`%APPDATA%\tuif\config.toml` のフルスペック設定テンプレートです。必要に応じてコピーし、お好みの項目を編集してご利用ください。

```toml
# ========================================================
# tuif 設定ファイル (`config.toml`)
# 保存先: %APPDATA%\tuif\config.toml
# ========================================================

# --------------------------------------------------------
# 1. 基本動作・操作挙動 ([general])
# --------------------------------------------------------
[general]
confirm_delete = true        # 削除・ごみ箱移動時に確認ダイアログを表示するか (default: true)
delete_to_trash = true       # 削除時にごみ箱へ送るか (false の場合は直接完全削除) (default: true)
dirs_first = false           # ソート時にフォルダを常にファイルより上に優先表示するか (default: false)
natural_sort = true          # 自然順ソート (file1, file2, file10) を使用するか (default: true)
scroll_offset = 2            # ツリーペイン等のスクロール余白行数 (default: 2)

# --------------------------------------------------------
# 2. 画面レイアウト・表示 ([layout])
# --------------------------------------------------------
[layout]
tree_width_percent = 24      # Drives / Tree ペインの横幅の割合 (10〜50, default: 24)
min_col_width = 24           # マルチカラム一覧表示時の1列あたりの最小文字幅 (10〜80, default: 24)
time_format = "%Y/%m/%d %H:%M" # 更新日時の表示フォーマット (default: "%Y/%m/%d %H:%M")
icons = "nerd"               # アイコン表示: "nerd", "unicode", "ascii", "none"

# --------------------------------------------------------
# 3. カラーテーマ ([theme] / [colors])
# --------------------------------------------------------
[theme]
# 利用可能プリセット: "default", "nord", "monokai", "catppuccin", "solarized-dark", "light"
preset = "nord"

# 個別カラー上書き (指定しない項目はプリセットの色が適用されます)
# 色指定形式: 標準カラー名 ("cyan", "yellow" 等) / 256色番号 ("0"〜"255") / HEXコード ("#88C0D0")
[colors]
bg = "#2E3440"                # 画面全体の背景色 ("none" または "reset" でターミナル背景透過)
border = "#88C0D0"            # アクティブペイン枠・モーダル枠
border_inactive = "#4C566A"   # 非アクティブペイン枠
cursor_fg = "#2E3440"         # カーソル行文字色
cursor_bg = "#88C0D0"         # カーソル行背景色
folder = "#81A1C1"            # ディレクトリ表示色
file = "#ECEFF4"              # 通常ファイル表示色
symlink = "#B48EAD"           # シンボリックリンク・ジャンクション色
executable = "#A3BE8C"        # 実行可能ファイル (.exe, .bat, .cmd, .ps1 等)
selected = "#EBCB8B"          # 複数選択マーク・ハイライト色
status_bar_fg = "#E5E9F0"     # ステータスバー文字色
status_bar_bg = "#3B4252"     # ステータスバー背景色
menu_bar_active_fg = "#2E3440"# メニューバーアクティブ項目文字色
menu_bar_active_bg = "#88C0D0"# メニューバーアクティブ項目背景色
tree_current = "#88C0D0"      # ツリーペインでのカレントフォルダ表示色
tree_cursor = "#EBCB8B"       # ツリーペインのカーソル色

# --------------------------------------------------------
# 4. キーマップ ([keymap])
# --------------------------------------------------------
[keymap]
open = "Enter"
open_default = "o, Shift+Enter"
run_script = "e"
properties = "i"
toggle_split_pane = "Ctrl+Backslash"
toggle_live_preview = "Alt+P"
pane_scroll_down = "Alt+J"
pane_scroll_up = "Alt+K"
go_parent = "Backspace, -"
exit = "q"
exit_and_cd = "Ctrl+q"
fuzzy_find_file = "Ctrl+P, Ctrl+F"
fuzzy_live_grep = "Ctrl+G, Shift+F"
fuzzy_jump_dir = "Alt+C, f"

# --------------------------------------------------------
# 5. 高速ファイル転送 ([transfer])
# --------------------------------------------------------
[transfer]
backend = "auto"             # "auto" (既定), "native", "robocopy", "fastcopy"
threads = 8                  # 並列スレッド数 (1〜32)
unbuffered_threshold_mb = 16 # 非バッファI/O閾値 (MiB)
fsync_on_new_file = false    # 新規コピー時のファイル単位 sync_all()
auto_external_backend = "robocopy" # auto 時の切替先: "robocopy" | "fastcopy"
auto_threshold_files = 500   # auto 切替ファイル数閾値
auto_threshold_mb = 512      # auto 切替合計サイズ閾値 (MiB)
fastcopy_path = ""           # fcp.exe / FastCopy.exe パス（空なら自動検出）

# --------------------------------------------------------
# 6. Windows Terminal 分割ペイン連携 ([pane])
# --------------------------------------------------------
[pane]
mode = "manual"              # "manual" (既定), "auto", "off"
direction = "vertical"       # "vertical" (左右) | "horizontal" (上下) | "auto"
size_percent = 55            # コンパニオンペインのサイズ割合 (20〜80)
min_auto_split_width = 120   # mode="auto" 自動分割の最小幅（桁数）
close_on_exit = true         # tuif 終了時に右ペインも自動クローズ
live_preview = false         # カーソル連動ライブプレビュー (Alt+P)
route_viewer = true          # ビューアを右ペインへ送る
route_editors = true         # CUI エディタを右ペインへ送る
route_scripts = true         # 非管理者スクリプト実行を右ペインへ送る

# --------------------------------------------------------
# 7. 画像ビューア ([viewer])
# --------------------------------------------------------
[viewer]
image_protocol = "auto"      # "auto" (WTではSixel、その他はSymbols), "sixel", "symbols", "off"
max_image_mb = 50            # 表示を許可する最大画像サイズ (MiB, 1〜512)
chafa_path = ""              # chafa.exe の明示パス（空なら PATH / WinGet / Scoop から自動検出）

# --------------------------------------------------------
# 8. プロパティ編集 ([properties])
# --------------------------------------------------------
[properties]
tool = "shell"               # "shell" (既定: Windows 標準プロパティ), "custom" (外部ツール)
custom_program = ""          # tool = "custom" 時の実行ファイル (例: "BulkFileChanger.exe")
custom_args = ["{path}"]     # 引数テンプレート ({path}, {dir})
custom_is_gui = true         # true = GUI 非ブロッキング起動, false = CUI 起動

# --------------------------------------------------------
# 9. 外部ツール連携 ([[external_apps]])
# --------------------------------------------------------
[[external_apps]]
name = "Neovim"
program = "nvim.exe"
args = ["{path}"]
key_chord = "Ctrl+Alt+V"
is_gui = false

[[external_apps]]
name = "VS Code"
program = "code"
args = ["{path}"]
key_chord = "Ctrl+Alt+E"
is_gui = true

[[external_apps]]
name = "Lazygit"
program = "lazygit.exe"
args = []
key_chord = "Ctrl+Alt+G"
is_gui = false
```
