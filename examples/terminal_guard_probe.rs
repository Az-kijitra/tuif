//! Actual console-mode checks, run in an isolated ConPTY by the Python harness.

use std::{io, process::Command};

use crossterm::terminal::is_raw_mode_enabled;
use tuif::tui::terminal_session::TerminalSession;

fn scenario(mode: &str) -> io::Result<()> {
    let mut session = TerminalSession::new()?;
    session.install_panic_hook();
    session.enter()?;
    assert!(is_raw_mode_enabled()?);
    match mode {
        "normal" => session.restore()?,
        "error" => return Err(io::Error::other("expected event/draw error")),
        "panic" => panic!("expected UI panic"),
        "external" => {
            let result = session.with_suspended(|| -> io::Result<()> {
                assert!(!is_raw_mode_enabled()?);
                let status = Command::new(std::env::current_exe()?)
                    .arg("check-cooked")
                    .status()?;
                assert!(status.success());
                Ok(())
            })?;
            result?;
            assert!(is_raw_mode_enabled()?);
        }
        "external-error" => {
            let result = session.with_suspended(|| {
                assert!(!is_raw_mode_enabled().unwrap());
                Err::<(), _>("expected external launch failure")
            })?;
            assert!(result.is_err());
            assert!(is_raw_mode_enabled()?);
        }
        "worker-panic" => {
            assert!(std::thread::spawn(|| panic!("expected worker panic"))
                .join()
                .is_err());
            assert!(is_raw_mode_enabled()?);
        }
        _ => return Err(io::Error::other("Unknown scenario")),
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "check-cooked" {
        assert!(!is_raw_mode_enabled()?);
        println!("EXTERNAL_COOKED_OK");
        return Ok(());
    }
    assert!(!is_raw_mode_enabled()?, "probe must start in shell mode");
    let result = std::panic::catch_unwind(|| scenario(&mode));
    match (mode.as_str(), result) {
        ("panic", Err(_)) | ("error", Ok(Err(_))) => {}
        ("normal" | "external" | "external-error" | "worker-panic", Ok(Ok(()))) => {}
        _ => return Err(io::Error::other("Unexpected scenario outcome")),
    }
    assert!(!is_raw_mode_enabled()?, "guard did not restore raw mode");
    println!("GUARD_PROBE_OK {mode} raw=false");
    Ok(())
}
