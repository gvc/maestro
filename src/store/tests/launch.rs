//! Ports of `internal/store/launch_test.go`: the tests of code in this module.

use super::*;

// go: internal/store TestSetChecked
#[test]
fn test_set_checked() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    let before = read_file(&path);

    s.set_checked("MAE-7", 1, true).unwrap();
    s.set_checked("MAE-7", 3, false).unwrap();
    let want = replace_once(
        &before,
        "- [ ] Reproduce with a test",
        "- [x] Reproduce with a test",
    );
    let want = replace_once(
        &want,
        "* [X] Star bullets count too",
        "* [ ] Star bullets count too",
    );
    assert_eq!(read_file(&path), want);

    // The fourth "- [ ]" line is in the Notes section: not an item.
    let err = s.set_checked("MAE-7", 4, true).unwrap_err();
    assert!(
        err.to_string().contains("the checklist has 3"),
        "set_checked(4) = {err}, want no item 4"
    );
    assert!(s.set_checked("MAE-7", 0, true).is_err());
    assert_eq!(read_file(&path), want, "a refused tick changed the file");
}
