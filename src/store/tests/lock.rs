//! The locks between maestro processes. Each lock opens its file anew, so two of them exclude each
//! other inside one process too.

use std::time::Duration;

use super::*;
use crate::exec::Deadline;

#[test]
fn a_tui_is_open_while_one_holds_its_lock() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path().join("home"));
    assert!(!s.tui_open(), "no home");

    let first = s.lock_tui().unwrap();
    let second = s.lock_tui().unwrap();
    assert!(s.tui_open());
    drop(first);
    assert!(s.tui_open(), "the second one is still open");
    drop(second);
    assert!(!s.tui_open());
}

#[test]
fn one_cleanup_waits_for_another() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let held = s.lock_cleanup(Deadline::NONE).unwrap();
    let late = s.lock_cleanup(Deadline::after(Duration::from_millis(80)));
    assert_eq!(
        late.unwrap_err().to_string(),
        "another maestro is still cleaning up"
    );
    drop(held);
    s.lock_cleanup(Deadline::NONE).unwrap();
}
