# 端末状態の管理

`tui::terminal_session::TerminalSession` が Raw mode、Alternate Screen、マウスキャプチャ、カーソル表示を管理します。`main.rs` は端末状態を変更する前にガードを作り、Ratatui の `Terminal` より長く保持します。

## ライフサイクル

1. `new()` で開始時の Raw mode を取得します。この時点では状態を変更しません。
2. `install_panic_hook()` を CLI で一度呼び、UI スレッドの panic 時には画面を戻してから元の panic hook に診断表示を委ねます。
3. `enter()` で TUI に切り替えます。一部だけ切り替わって失敗した場合も復旧を試み、元のエラーを返します。
4. 通常終了では `restore()` を呼びます。途中の `?` や panic の巻き戻しでは `Drop` が復旧します。

復旧処理はカーソル表示、マウスキャプチャ解除、Alternate Screen 終了、開始時の Raw mode の復元をすべて試します。一つの操作が失敗しても後続を省略せず、明示的な復旧では最初のエラーを返します。復旧失敗が残った場合は `Drop` でも再試行します。`Drop` 内の診断出力に失敗しても panic は発生させません。

## 外部 CUI アプリへの受け渡し

`with_suspended()` は外部ツールの前に端末を復旧し、ツールがエラーを返した場合も TUI へ戻します。復旧自体に失敗した場合は外部ツールを実行しません。再入場に失敗した場合も部分的な状態を後始末してエラーを返します。

外部ツール実行中の panic はシェルの状態を維持して終了します。バックグラウンドスレッドの panic では UI スレッドの端末を解除しません。

## 検証

通常の `cargo test` では失敗を注入できる端末制御を使い、初期化の各段階、復旧途中、外部ツールへの受け渡し、再入場、`?`、panic、二重復旧を検証します。

実際の Windows 端末状態は ConPTY と `examples/terminal_guard_probe.rs` で確認します。Raw mode の復元、Alternate Screen とカーソル表示の制御出力、panic 診断の順序、外部子プロセスが Raw mode を引き継がないことを検証します。

```powershell
cargo build --release --locked --bins --examples
python tools/measure_performance.py `
  --exe target/release/tuif.exe `
  --core-exe target/release/examples/perf_baseline.exe `
  --guard-probe target/release/examples/terminal_guard_probe.exe `
  --probe-only `
  --output target/terminal-check-new `
  --fixtures target/perf-baseline/fixtures
```

Python 3.11 以上が必要です。出力先には未使用の名前を指定してください。設定は子プロセス専用の `APPDATA` に分離します。

## 保証の範囲

このガードは tuif が開始した通常の TUI セッションを対象とします。任意の既存 Alternate Screen やマウス設定を取得して復元する API ではありません。Raw mode は開始時の値に戻し、カーソルは表示、マウスキャプチャは解除します。

プロセスの強制終了、`panic=abort`、OS 終了、端末切断、OS・標準出力自体の故障では後始末を完遂できません。これらを含めた完全な復旧を保証するものではありません。
