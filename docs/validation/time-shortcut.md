# 更新日時列のキー競合と修正

2026-12-30 UTC、更新日時列の主キーを `Ctrl+T` に変更しました。

Windows Terminalでは既定で `Ctrl+Shift+T` が新しいタブを開くため、tuifへ届きません。新規タブの既定プロファイルがPowerShellならPowerShellが開きます。[Microsoftの説明](https://learn.microsoft.com/windows/terminal/install)でもこの割り当てが示されています。このPCではWindows Terminalの稼働を確認し、tuifのカスタムキーマップは空でした。tuifのPowerShell起動キーは `Ctrl+Alt+C` で、更新日時との内部競合ではありませんでした。

## 変更

- 更新日時列の主キーを `Ctrl+T` に変更。`Ctrl+Shift+T` は端末が転送した場合の互換エイリアスとして維持。
- Viewメニューに実際の主キーを表示し、カスタムキーマップにも追従。
- 切替時に `Modified column: ON` / `OFF` を表示。
- Windows Terminalの設定とユーザーのtuif設定ファイルは変更しない。

## 検証

- 追加した4テストで、Ctrl+Tによる切替、外部アプリ起動要求が出ないこと、旧キーの互換性、PowerShell用キーとの分離、カスタムキーのメニュー反映を確認。
- 関連する既存の単体テスト13件と表示切替テスト1件も成功。
- `cargo fmt --check`、`cargo clippy --locked --offline --all-targets -- -D warnings`、releaseビルド成功。
- 修正版tuif.exeをConPTYで起動し、Ctrl+Tの実入力で日時列の表示・非表示とON/OFF通知を確認。
- Viewメニューの `Modified Column [✓] (Ctrl+T)` 表示と、再起動後の日時表示設定の保持を確認。
- 終了時のAlternate Screen終了・カーソル表示の制御出力を確認。

実起動検証は専用APPDATAと生成したファイルを使い、120×28・ASCIIアイコンで実施しました。表示テスト用の更新時刻はUTCの2026-01-02 03:04に固定しています。日時整形のタイムゾーン処理は今回変更していません。Windows TerminalのGUIに対するキー操作は行っていません。

このPCで起動中だった `C:\Users\14254\AppData\Local\Programs\tuif\tuif.exe` は修正版と別のバイナリでした。インストール済み版は差し替えていません。修正版はリポジトリ内の `target/release/tuif.exe` です。

- [実行ファイルのSHA256と検証結果](time-shortcut-2026-12-30.json)
- [日時列の表示](shortcut-time-visible.txt)
- [日時列の非表示](shortcut-time-hidden.txt)
- [Viewメニュー](shortcut-view-menu.txt)

生の端末出力とテストログは `target/time-shortcut-check/` に保存しています。
