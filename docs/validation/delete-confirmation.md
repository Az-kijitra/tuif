# 削除確認とWindows系基本キーの検証

削除確認を `OverlayMode::Input` から専用の `ConfirmDelete` へ分離しました。バックグラウンド削除処理は既存のものを使い、入力欄・文字カーソルを表示しません。

- ごみ箱移動、完全削除、リモート削除で見出しと復元可否を区別。
- 対象件数・名前を最大3件表示し、残りの件数を表示。日本語名は表示幅で省略。
- Delete/CancelボタンをTab・矢印・Enter・マウスで操作。初期選択は従来のEnter確認動作を維持するDelete。
- Yで実行、Esc/Nでキャンセル。文字入力・Ctrl+Y・背面へのクリックでは削除しない。
- 確認無効設定と既存の非同期処理は維持。

## 結果

`cargo fmt --check`、`cargo clippy --locked --offline --all-targets -- -D warnings`、`cargo build --locked --offline --release` に成功しました。

`cargo test --locked --offline -- --test-threads=1` は945件成功、失敗0件、ドキュメント例15件は既存どおりignoredです。TEMP/TMPを `target/delete-confirm-check/tmp` に向けて実施しました。最初に既定のTEMPで実行した際は既存のアーカイブ・パス正規化テスト115件が失敗しましたが、作業領域内のTEMPではすべて成功しています。このためにプロダクションコードは変更していません。

追加した6件は表示内容、既存確認キー、選択してキャンセル、編集不可、修飾キーによる誤実行防止、マウス、リモート確認のキャンセル、日本語名と件数、80×24・40×12・18×6・1×1・0×0での描画と当たり判定を検証します。

release版をWindowsのConPTYで実起動し、120×28で次を検証しました。専用APPDATAと生成したファイルだけを使用しています。

- Ctrl+A/C/Vでファイルをコピーし、元とコピー先の内容が一致。
- Ctrl+X/Vで移動し、移動元が消え、移動先の内容が一致。
- Deleteでごみ箱確認、Shift+Deleteで完全削除確認を表示。
- Tab→Enter、Esc、Cancelクリックでキャンセルし、対象が残ることを確認。
- Deleteクリックで生成したファイルを完全削除し、別フォルダのファイルは残ることを確認。
- 完了後の検索操作と終了、Alternate Screen終了・カーソル表示への復帰を確認。

この試験では以前のユーザー許可に基づいてOSのファイルクリップボードを上書きします。再実行には同じ許可が必要です。再現用スクリプトは `tools/check_delete_confirmation_ui.py`、ログと端末出力は `target/delete-confirm-check/` にあります。

Windows TerminalのGUIを操作した試験ではありません。Ctrl+C/Vが端末からアプリに渡された場合の実行を確認しています。このPCの端末には両キーのコピー／貼り付け割り当てがあり、特にCtrl+Vは端末に処理されます。ユーザーの指定どおり設定は変更せず、変更前後のSHA256一致を確認しました。設定手順と代替キーy/x/pは [ユーザーマニュアル](../user_manual.md) に記載しています。

起動中のインストール版 `C:\Users\14254\AppData\Local\Programs\tuif\tuif.exe` は差し替えていません。修正版は `target/release/tuif.exe` です。

- [実行ファイルSHA256と検証結果](delete-confirmation.json)
- [ごみ箱への移動確認](delete-trash-dialog.txt)
- [完全削除確認](delete-permanent-dialog.txt)
