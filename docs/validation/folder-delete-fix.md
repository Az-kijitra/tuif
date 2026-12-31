# Windowsのフォルダ削除修正

Filesでフォルダを選んでDeleteする経路を調査しました。使用中のフォルダをモデル化したディレクトリハンドルを保持すると、旧実装ではフォルダ本体が残り、中のファイルが消えて `1 succeeded / 0 failed` と表示されることを再現しました。

Windows向けのtrash 3.3.1実装は対象フォルダを再帰列挙し、子から順に個別の削除を予約します。さらに `PerformOperations` の成功だけで処理を成功と判定し、中断を確認していませんでした。

Windows専用の小さなモジュールにCOM処理をまとめ、選んだフォルダ自体を1件の `IFileOperation::DeleteItem` としてごみ箱へ渡すように変更しました。子を別々に削除しません。COM初期化・終了のガード、結果・中断フラグ・元のパスが消えたことの確認を行います。失敗時は成功扱いにせず、ステータス行に最初の理由も表示します。完全削除とWindows以外の処理は変更していません。

Microsoftのドキュメントでは、成功コードでもシステムやユーザーによって中断される場合があるため、[GetAnyOperationsAborted](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-getanyoperationsaborted)で確認するよう説明しています。[DeleteItem](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-deleteitem)にはフォルダそのものを指定できます。

## 検証

- Filesでフォルダを選んでDelete / Shift+Deleteしたとき、対象がフォルダ自体であり、フォルダごと消えること。
- 使用中のフォルダは失敗扱いになり、中の検証用ファイルを保持すること。旧実装で失敗し、修正後に成功する回帰テスト。
- 実ユーザーのごみ箱で、生成したフォルダが1項目として存在し、日本語名のファイル・入れ子のファイル・空フォルダを含めて復元できること。このテストだけは通常実行時はignoreし、サンドボックス外で明示実行しました。既存のごみ箱項目は変更していません。
- 全体の自動テスト947件成功、失敗0件。上記の明示実行した復元テスト1件も成功。通常は復元テスト1件と既存ドキュメント例15件がignored。
- テスト用TEMP/TMPは `target/folder-delete-check/tmp` に隔離。ログは `target/folder-delete-check/` に保存。

Windowsでは別プロセスや起動元のターミナルがフォルダを使用していると削除できません。その場合は使用を終了してから再試行してください。本修正は既に削除されたファイルを自動復元するものではありません。

`cargo fmt --check`、`cargo clippy --locked --offline --all-targets -- -D warnings`、releaseビルドも成功しました。

修正版releaseと更新したインストール先の両方を実ユーザーのConPTYで起動し、Deleteによるフォルダ全体の削除、使用中フォルダの内容保持・失敗表示、その後の検索・終了と端末復旧を確認しました。生成したファイルだけを使用し、Windows TerminalのGUI操作はしていません。

パッケージは `dist/folder-delete-fix/tuif-v0.1.2-windows-x86_64.zip` です。パッケージ内exe・実起動検証したexe・インストール先exeのSHA256一致を確認しました。既存exeは退避し、ユーザー設定とWindows Terminal設定は変更していません。開いている旧版のウィンドウには再起動後に反映されます。バージョン表記は0.1.2のままです。

[SHA256と検証・インストール記録](folder-delete-fix.json)
