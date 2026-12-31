use std::sync::{Arc, Mutex};

use super::*;

struct State {
    raw: bool,
    alternate: bool,
    mouse: bool,
    cursor: bool,
    operations: Vec<Operation>,
}

struct FakeTerminal {
    state: Arc<Mutex<State>>,
    failures: Vec<usize>,
}

impl TerminalControl for FakeTerminal {
    fn raw_enabled(&self) -> io::Result<bool> {
        if self.failures.contains(&0) {
            return Err(io::Error::other("raw query failed"));
        }
        Ok(self.state.lock().unwrap().raw)
    }

    fn apply(&mut self, operation: Operation) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.operations.push(operation);
        match operation {
            Operation::Raw(on) => state.raw = on,
            Operation::Alternate(on) => state.alternate = on,
            Operation::Mouse(on) => state.mouse = on,
            Operation::Cursor(on) => state.cursor = on,
        }
        // Fail after the side effect to simulate a partially successful write.
        let call = state.operations.len();
        if self.failures.contains(&call) {
            return Err(io::Error::other(format!("injected failure {call}")));
        }
        Ok(())
    }
}

fn fixture(raw: bool, failures: &[usize]) -> (Guard<FakeTerminal>, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(State {
        raw,
        alternate: false,
        mouse: false,
        cursor: true,
        operations: Vec::new(),
    }));
    let guard = Guard::new(FakeTerminal {
        state: state.clone(),
        failures: failures.to_vec(),
    })
    .unwrap();
    (guard, state)
}

fn assert_shell(state: &Arc<Mutex<State>>, original_raw: bool) {
    let state = state.lock().unwrap();
    assert_eq!(state.raw, original_raw);
    assert!(!state.alternate);
    assert!(!state.mouse);
    assert!(state.cursor);
}

#[test]
fn normal_drop_and_question_mark_restore_the_shell() {
    for early_error in [false, true] {
        let (mut guard, state) = fixture(false, &[]);
        let result = (move || -> io::Result<()> {
            guard.enter()?;
            if early_error {
                return Err(io::Error::other("draw or event read failed"));
            }
            Ok(())
        })();
        assert_eq!(result.is_err(), early_error);
        assert_shell(&state, false);
    }
}

#[test]
fn failed_initial_query_does_not_change_terminal_state() {
    let (_, state) = fixture(false, &[]);
    let result = Guard::new(FakeTerminal {
        state: state.clone(),
        failures: vec![0],
    });
    assert!(result.is_err());
    assert!(state.lock().unwrap().operations.is_empty());
    assert_shell(&state, false);
}

#[test]
fn failed_suspension_does_not_launch_the_external_tool() {
    let (mut guard, state) = fixture(false, &[6]);
    guard.enter().unwrap();
    let mut launched = false;
    assert!(guard.with_suspended(|| launched = true).is_err());
    assert!(!launched);
    drop(guard);
    assert_shell(&state, false);
}

#[test]
fn every_partial_initialization_failure_is_rolled_back() {
    for call in 1..=4 {
        let (mut guard, state) = fixture(false, &[call]);
        assert!(guard
            .enter()
            .unwrap_err()
            .to_string()
            .contains(&call.to_string()));
        assert_shell(&state, false);
        drop(guard);
        assert_shell(&state, false);
    }
}

#[test]
fn external_tool_success_and_failure_both_resume_the_tui() {
    for child_failed in [false, true] {
        let (mut guard, state) = fixture(false, &[]);
        guard.enter().unwrap();
        let child = guard
            .with_suspended(|| {
                assert_shell(&state, false);
                if child_failed {
                    Err("child launch failed")
                } else {
                    Ok(())
                }
            })
            .unwrap();
        assert_eq!(child.is_err(), child_failed);
        {
            let state = state.lock().unwrap();
            assert!(state.raw && state.alternate && state.mouse && !state.cursor);
        }
        drop(guard);
        assert_shell(&state, false);
    }
}

#[test]
fn every_partial_resume_failure_is_rolled_back() {
    for call in 9..=12 {
        let (mut guard, state) = fixture(false, &[call]);
        guard.enter().unwrap();
        assert!(guard
            .with_suspended(|| assert_shell(&state, false))
            .is_err());
        assert_shell(&state, false);
        drop(guard);
        assert_shell(&state, false);
    }
}

#[test]
fn cleanup_failure_does_not_skip_remaining_steps_and_drop_retries() {
    let (mut guard, state) = fixture(false, &[6, 7]);
    guard.enter().unwrap();
    let error = guard.restore().unwrap_err();
    assert!(error.to_string().contains("failure 6"));
    assert_shell(&state, false);
    assert_eq!(state.lock().unwrap().operations.len(), 8);
    drop(guard);
    assert_shell(&state, false);
    assert_eq!(state.lock().unwrap().operations.len(), 12);
}

#[test]
fn explicit_restore_is_idempotent_and_preserves_preexisting_raw_mode() {
    let (mut guard, state) = fixture(true, &[]);
    guard.enter().unwrap();
    guard.enter().unwrap();
    guard.restore().unwrap();
    assert_shell(&state, true);
    let operations = state.lock().unwrap().operations.len();
    guard.restore().unwrap();
    drop(guard);
    assert_eq!(state.lock().unwrap().operations.len(), operations);
}

#[test]
fn panic_in_ui_or_external_tool_leaves_the_shell_restored() {
    for in_external_tool in [false, true] {
        let (mut guard, state) = fixture(false, &[]);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            guard.enter().unwrap();
            if in_external_tool {
                let _ = guard.with_suspended(|| panic!("external panic"));
            } else {
                panic!("UI panic");
            }
        }));
        assert!(result.is_err());
        assert_shell(&state, false);
    }
}
