# Changelog

このプロジェクトの主な変更点を記録します。
書式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に、バージョン番号は [Semantic Versioning](https://semver.org/lang/ja/) に従います。

## [Unreleased]

### 追加
- [Microsoft Edit](https://github.com/microsoft/edit) (`edit.exe`) を組み込みの外部 CUI エディタ **`Open in Microsoft Edit` (`Ctrl+Alt+M`)** として追加しました（既定の Neovim `Ctrl+Alt+V` と併用可能）。ファイル選択時は対象ファイルを直接開き、フォルダ選択時はそのフォルダを作業ディレクトリとして起動します。Windows Terminal 分割ペイン連携（`route_editors = true`）にも対応しています。
- 単一ファイル／フォルダのプロパティ編集機能を追加しました（`i` キー、アクションメニュー `;` / 右クリック、メニューバー `File` → `Properties... (i)`）。
  - 既定（`[properties] tool = "shell"`）では、独立したバックグラウンドヘルパー経由で Windows 標準のプロパティダイアログ（属性・ブロック解除・セキュリティ/NTFS 権限・詳細情報など）を開きます（`tuif` 本体をブロックせず、`tuif` を終了してもダイアログは閉じません）。
  - 誤編集を防ぐため、2 件以上が選択されている状態で実行した場合はメッセージを表示して中断します（1 件選択時はその 1 件、未選択時はカーソル上の項目、ツリーペインでは選択中のローカルフォルダを対象）。
  - `config.toml` の `[properties]` で `tool = "custom"` と `custom_program` / `custom_args`（`{path}`, `{dir}`）/ `custom_is_gui` を設定することで、任意の外部プロパティツール（`BulkFileChanger` 等）への差し替えにも対応しました。

## [0.5.0] - 2026-12-31

### 追加
- `chafa` による画像ビューア機能を追加しました（`png` / `jpg` / `jpeg` / `bmp` / `gif` / `webp` / `ico` / `tif` / `tiff` / `svg` / `avif` / `heic` 等に対応）。Windows Terminal（v1.22+）では Sixel グラフィックスによる写真画質表示、非対応端末では 24-bit TrueColor Symbols 表示に自動対応し、`m` キーで切替できます。内蔵フルスクリーン表示に加え、WT コンパニオンペイン表示および `Alt+P` ライブプレビュー追従にも対応しました（`[viewer]` セクションで設定可能）。
- ローカル間の高速ファイル移動・コピー機能を追加しました。内蔵の Rust 並列コピー＋Win32 `CopyFileExW`（非バッファ I/O・バイト進捗・転送速度表示・巨大ファイル途中キャンセル対応）と、外部バックエンド（Windows 標準 `robocopy` / `FastCopy`）の両方に対応し、`[transfer] backend = "auto"`（既定）では 500 ファイルまたは 512 MiB 以上の大規模転送を自動で外部バックエンドへ切り替えます。
- Windows Terminal 分割ペイン連携（コンパニオンペイン）を追加しました（既定 `[pane] mode = "manual"`）。`Ctrl+\`・`tuif --split`・既存右ペインでの `tfp`（`tuif --pane`）により、内蔵ビューア（`Enter` / `Alt+P` ライブプレビュー / `Alt+J`・`Alt+K` リモートスクロール）・CUI エディタ（`nvim` 等、終了後フォーカス自動復帰）・非管理者スクリプト実行結果のリアルタイム出力を別ペインへ統合表示します。右ペインは `config.toml` のテーマと元の Windows Terminal プロファイル（`WT_PROFILE_ID`）を引き継ぎます。
- コピー・移動の表示を削除・ZIPと同じ下端の簡易的な動作中表示に統一しました。上書き確認とEscによる中断要求は維持し、表示用の事前集計と進捗ウィンドウを廃止しました。同一サーバー内の移動もバックグラウンドで実行します。
- ZIP圧縮・展開にも、200ms以上かかる場合の簡易的な動作中表示を追加しました。ワーカースレッドで処理し、完了・失敗後は選択を保持して一覧を更新します。
- 削除・ごみ箱移動・リモート削除をバックグラウンドで実行し、200ms以上かかる場合は下端に回転記号と処理名を表示するようになりました。処理中は追加操作を抑止し、完了後に結果を表示して一覧を更新します。
- releaseビルドの性能測定ツールと端末復旧のConPTY検証を追加し、このPCでの基準値を `docs/performance/baseline.md` に記録しました。
- Drives / Tree と Files の境界をマウスで左右にドラッグして、ツリーの幅を変更できるようになりました。変更した幅は保存され、次回起動時にも復元されます。
- `package.bat` を追加しました。実行ポリシーのオプションを手入力せずに配布 ZIP を作成できます。`-NoBuild` などの引数も渡せます。
- Python スクリプト（`.py`）も `e` キーやアクションメニューから通常実行・管理者実行（UAC）を選べるようになりました。PATH 上の `python.exe` を優先し、見つからない場合は `py.exe -3` を使用します。

### 修正
- ファイル操作のデータ保全を見直し、SFTP移動でSkipした元データの削除、転送失敗時の既存ファイル消失、移動元削除失敗の成功扱いを修正しました。ローカルコピーの確定、クリップボード世代管理、ZIP既存出力の保護も強化しました。詳細は `docs/validation/file-operation-safety.md` を参照してください。
- Windowsで使用中のフォルダをDeleteすると、中のファイルだけが消え、フォルダが残っても成功と表示される問題を修正しました。フォルダ全体を1件としてごみ箱へ移し、中断・失敗を検出して理由を表示します。
- 削除確認を入力欄から、対象名・復元可否・Delete/Cancelボタンを持つ専用ダイアログに変更しました。Tab・矢印・Enterとマウスで選択でき、従来のY・Esc・Nも使えます。
- Windows Terminalの新規タブと競合する更新日時列の主キーを `Ctrl+Shift+T` から `Ctrl+T` に変更しました。Viewメニューには実際の主キーを表示し、切替時にON/OFFを通知します。旧キーは端末から届く場合の互換エイリアスとして維持します。
- 開く操作のメニュー名を `Open in tuif` と `Open with Windows Default App` に変更しました。長い名前が見切れないようにFileメニューを広げました。
- 一覧取得とツリー再構築で同じフォルダを二重に列挙する処理を省き、自然順ソート中のメモリ確保と通常ソートの小文字化を削減しました。改善前後の測定は `docs/performance/list-tree-optimization.md` に記録しています。
- 端末状態を管理するガードを導入しました。描画・イベント取得のエラーや初期化途中の失敗でも復旧を試み、外部 CUI アプリへの受け渡しと再入場の処理を共通化しました。
- `Ctrl+Alt+E` で Explorer を開くとき、選択項目ではなく tuif で表示中のローカルフォルダを開くよう修正しました。Explorer 向けのパス・引用符の扱いも修正し、空白やカンマを含むパスで既定フォルダが開く問題を防ぎます。
- 従来型 Windows コンソールで報告される行数が実際の表示領域を超える場合に、下端のステータス行が見切れる問題を修正しました。描画とマウス操作に使うサイズを、完全に表示できるセル数に揃えます。

## [0.1.2] - 2026-11-08

### 修正
- ローカルフォルダで「新規フォルダ作成」(`A` / `Ctrl+Shift+N` / メニュー) が常に `InvalidKind` で失敗していた問題を修正しました。
- SFTP 接続プロファイルの編集画面で、`2222` など同じ数字が続くポート番号を入力できなかった問題を修正しました。新規プロファイルのポート欄は空欄で始まり、空欄のまま保存すると `22` になります。

### その他
- 内部構造を整理しました（`src/app.rs` をモジュールに分割）。動作は変わりません。
- 結合テストが開発者の実際の設定フォルダ (`%APPDATA%\tuif`) を読み書きしないようにしました。

## [0.1.1] - 2026-11-08

### 追加
- ファイル一覧とツリーにアイコンを表示します。`config.toml` の `[layout]` にある `icons` で `"nerd"`（Nerd Font、既定）/ `"unicode"`（絵文字）/ `"ascii"` / `"none"` を選べます。
- `tuif --init-config`: `config.toml` が無いときにテンプレートを作成します。エディタは開かず、既存のファイルは変更しません。

### 修正
- `config.toml` の `[[external_apps]]` が読み込まれていなかった問題を修正しました。組み込みツールと同じ名前なら置き換え、それ以外は追加します。設定に誤りがあれば起動時にステータスバーへ表示します。
- 設定テンプレートに、実際には読み込まれない項目（`[layout]` の `show_tree` / `show_hidden` / `show_size` / `show_time`）が含まれていた問題を修正しました。
- インストーラー (`install.ps1`)
  - `irm ... | iex` でインストールしたときに `uninstall.ps1` が配置されなかった問題を修正しました。
  - ユーザー PATH を更新すると、`%USERPROFILE%` などの環境変数を含む既存のエントリが展開済みの固定パスに置き換わる問題を修正しました（アンインストール時も同様）。
  - `irm ... | iex` で実行したあと、変数や `$ErrorActionPreference` の変更が呼び出し元のシェルに残る問題を修正しました。
- アンインストーラー (`uninstall.ps1`) はインストール先フォルダを丸ごと削除せず、tuif が作成したファイルだけを削除するようになりました。
- ユーザーマニュアルで `j` / `k` に対応する矢印キーが逆に書かれていた誤りを修正しました。

### セキュリティ
- インストーラーはダウンロードした `tuif.exe` を、リリースに添付した `tuif.exe.sha256` で検証するようになりました。

### その他
- リリースに `tuif.exe.sha256`・`install.ps1`・`uninstall.ps1` を添付するようにしました。
- CI に release ビルドと PowerShell スクリプトの静的解析 (PSScriptAnalyzer) を追加しました。

## [0.1.0] - 2026-11-05

最初の公開リリースです。

- Vim 風キー操作とマウス操作に対応した、ツリーとマルチカラム一覧の TUI ファイラー
- Windows エクスプローラーとのクリップボード連携 (`CF_HDROP`)、ごみ箱への削除
- 内蔵テキスト / Markdown ビューア（UTF-8 / UTF-16 / Shift_JIS 自動判別）
- ZIP の作成と展開（CP932 エントリ名対応）
- SFTP 接続（TOFU によるホスト鍵確認、Windows 資格情報マネージャーへのパスワード保存）
- fzf / ripgrep / bat / Neovim / Lazygit / VS Code / pwsh との連携
- PowerShell の cd on exit (`tf`) と、ワンライナーで導入できるインストーラー
- 6 種類のテーマ、色の個別上書き、キーマップのカスタマイズ

[Unreleased]: https://github.com/Az-kijitra/tuif/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/Az-kijitra/tuif/compare/v0.1.2...v0.5.0
[0.1.2]: https://github.com/Az-kijitra/tuif/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Az-kijitra/tuif/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Az-kijitra/tuif/releases/tag/v0.1.0
