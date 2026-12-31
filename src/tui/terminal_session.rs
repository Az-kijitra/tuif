//! Own raw mode, the alternate screen, mouse capture and cursor visibility.
//!
//! Explicit restoration reports errors; Drop is a best-effort fallback and
//! always attempts every cleanup operation, including after partial setup.

use std::io::{self, Write};

use crossterm::{
    cursor::{Hide, Show},
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, is_raw_mode_enabled, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Raw(bool),
    Alternate(bool),
    Mouse(bool),
    Cursor(bool),
}

trait TerminalControl {
    fn raw_enabled(&self) -> io::Result<bool>;
    fn apply(&mut self, operation: Operation) -> io::Result<()>;
}

struct SystemTerminal;

impl TerminalControl for SystemTerminal {
    fn raw_enabled(&self) -> io::Result<bool> {
        is_raw_mode_enabled()
    }

    fn apply(&mut self, operation: Operation) -> io::Result<()> {
        match operation {
            Operation::Raw(true) => enable_raw_mode(),
            Operation::Raw(false) => disable_raw_mode(),
            Operation::Alternate(true) => execute!(io::stdout(), EnterAlternateScreen),
            Operation::Alternate(false) => execute!(io::stdout(), LeaveAlternateScreen),
            Operation::Mouse(true) => execute!(io::stdout(), EnableMouseCapture),
            Operation::Mouse(false) => execute!(io::stdout(), DisableMouseCapture),
            Operation::Cursor(true) => execute!(io::stdout(), Show),
            Operation::Cursor(false) => execute!(io::stdout(), Hide),
        }
    }
}

fn restore_control(control: &mut impl TerminalControl, original_raw: bool) -> io::Result<()> {
    let mut first_error = None;
    for operation in [
        Operation::Cursor(true),
        Operation::Mouse(false),
        Operation::Alternate(false),
        Operation::Raw(original_raw),
    ] {
        match control.apply(operation) {
            Err(error) if first_error.is_none() => first_error = Some(error),
            _ => {}
        }
    }
    first_error.map_or(Ok(()), Err)
}

struct Guard<C: TerminalControl> {
    control: C,
    original_raw: bool,
    active: bool,
    needs_restore: bool,
}

impl<C: TerminalControl> Guard<C> {
    fn new(control: C) -> io::Result<Self> {
        let original_raw = control.raw_enabled()?;
        Ok(Self {
            control,
            original_raw,
            active: false,
            needs_restore: false,
        })
    }

    fn enter(&mut self) -> io::Result<()> {
        if self.active {
            return Ok(());
        }
        self.restore()?;
        // Set before the first operation: an operation can partially succeed
        // before returning a write/flush error.
        self.needs_restore = true;
        for operation in [
            Operation::Raw(true),
            Operation::Alternate(true),
            Operation::Mouse(true),
            Operation::Cursor(false),
        ] {
            if let Err(error) = self.control.apply(operation) {
                let _ = self.restore();
                return Err(error);
            }
        }
        self.active = true;
        Ok(())
    }

    fn restore(&mut self) -> io::Result<()> {
        if !self.needs_restore {
            return Ok(());
        }
        self.active = false;
        let result = restore_control(&mut self.control, self.original_raw);
        self.needs_restore = result.is_err();
        result
    }

    fn with_suspended<T>(&mut self, action: impl FnOnce() -> T) -> io::Result<T> {
        let resume = self.active;
        self.restore()?;
        let value = action();
        if resume {
            self.enter()?;
        }
        Ok(value)
    }
}

impl<C: TerminalControl> Drop for Guard<C> {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            // Never panic while unwinding, even if stderr is also unavailable.
            let _ = writeln!(io::stderr(), "Could not restore terminal: {error}");
        }
    }
}

/// One UI-thread terminal session. Construct before entering TUI mode and keep
/// it alive longer than Ratatui's Terminal so all early returns are protected.
pub struct TerminalSession {
    guard: Guard<SystemTerminal>,
}

impl TerminalSession {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            guard: Guard::new(SystemTerminal)?,
        })
    }

    /// Install once in the CLI, before enter(). Restore before the original
    /// hook prints a UI-thread panic so the diagnostic survives leaving TUI.
    pub fn install_panic_hook(&self) {
        let previous = std::panic::take_hook();
        let original_raw = self.guard.original_raw;
        let owner = std::thread::current().id();
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == owner {
                let _ = restore_control(&mut SystemTerminal, original_raw);
            }
            previous(info);
        }));
    }

    pub fn enter(&mut self) -> io::Result<()> {
        self.guard.enter()
    }

    /// Restore shell mode, run an external tool, then re-enter TUI mode even
    /// when the tool returns an error. An unwinding panic leaves shell mode.
    pub fn with_suspended<T>(&mut self, action: impl FnOnce() -> T) -> io::Result<T> {
        self.guard.with_suspended(action)
    }

    pub fn restore(&mut self) -> io::Result<()> {
        self.guard.restore()
    }
}

#[cfg(test)]
#[path = "terminal_session_tests.rs"]
mod tests;
