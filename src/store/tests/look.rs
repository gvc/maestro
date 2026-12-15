//! Tests of the saved look.

use std::fs;

use super::*;
use crate::store::{LOOK_FILE, Look};

#[test]
fn the_look_is_plain_until_it_is_set() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path().join("new home"));
    assert_eq!(s.look().unwrap(), Look::Plain);
    for look in [Look::Cyber, Look::Plain, Look::Cyber] {
        s.set_look(look).unwrap();
        assert_eq!(s.look().unwrap(), look);
    }

    // A file that a later maestro wrote, or a hand, does not stop this one.
    let path = s.home.join(LOOK_FILE);
    assert_eq!(fs::read_to_string(&path).unwrap(), "cyber\n");
    fs::write(&path, "vaporwave\n").unwrap();
    assert_eq!(s.look().unwrap(), Look::Plain);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(s.look().is_err(), "a folder is no look");
}
