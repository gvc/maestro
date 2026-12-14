//! Ports of `internal/store/launch_test.go`.

use serde_json::{Value, json};

use super::*;
use crate::error::{Error, ErrorKind};
use crate::store::{Cleanup, LAUNCHES_DIR, Launch, PrPane, RexPane};

fn launch(project: &str, id: &str, branch: &str) -> Launch {
    Launch {
        project: project.into(),
        id: id.into(),
        branch: branch.into(),
        ..Launch::default()
    }
}

/// Reads a JSON file as a generic value.
fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&read_file(path)).unwrap()
}

// go: internal/store TestCreateLaunchWritesRecord
#[test]
fn test_create_launch_writes_record() {
    let (_home, s) = new_test_store();
    let mut l = Launch {
        project: "maestro".into(),
        id: "MAE-1".into(),
        session_id: "0b6f5c1e-8a7d-4c3b-9e2f-1a2b3c4d5e6f".into(),
        worktree: "/r/maestro/.claude/worktrees/MAE-1".into(),
        branch: "dev/mae-1-fix-it".into(),
        launched: Some(fixed_now()),
        ..Launch::default()
    };
    s.create_launch(&l).unwrap();
    let path = s.home.join("launches").join("maestro").join("MAE-1.json");
    assert_eq!(s.launch_path("maestro", "MAE-1"), path);
    let want = r#"{
  "session_id": "0b6f5c1e-8a7d-4c3b-9e2f-1a2b3c4d5e6f",
  "worktree": "/r/maestro/.claude/worktrees/MAE-1",
  "branch": "dev/mae-1-fix-it",
  "launched": "2026-12-08T18:30:00-03:00"
}
"#;
    assert_eq!(
        String::from_utf8(read_file(&path)).unwrap(),
        want,
        "record before the pane"
    );

    l.rex = RexPane {
        session: "session:1".into(),
        tab: "window:1".into(),
        pane: "block:1".into(),
    };
    s.save_launch(&l).unwrap();
    assert_eq!(
        read_json(&path)["rex"],
        json!({"session": "session:1", "tab": "window:1", "pane": "block:1"})
    );

    let back = s.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(back, l);
}

// go: internal/store TestCreateLaunchRefusesSecondRecord
#[test]
fn test_create_launch_refuses_second_record() {
    let (_home, s) = new_test_store();
    let mut l = Launch {
        session_id: "first".into(),
        ..launch("maestro", "MAE-1", "")
    };
    s.create_launch(&l).unwrap();
    l.session_id = "second".into();
    let err = s.create_launch(&l).unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::Launched,
        "second create_launch: {err}"
    );
    let got = s.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(got.session_id, "first", "want the first record kept");
}

// go: internal/store TestLaunchRecordRefusesBadKeys
#[test]
fn test_launch_record_refuses_bad_keys() {
    let (_home, s) = new_test_store();
    for l in [
        launch("maestro", "mae-1", ""),
        launch("../x", "MAE-1", ""),
        launch("", "MAE-1", ""),
    ] {
        assert!(
            s.create_launch(&l).is_err(),
            "create_launch({:?}, {:?}) = Ok, want an error",
            l.project,
            l.id
        );
    }
    assert!(
        !s.home.join(LAUNCHES_DIR).exists(),
        "launches dir exists after refused writes"
    );
}

// go: internal/store TestUpdateLaunch
#[test]
fn test_update_launch() {
    let (_home, s) = new_test_store();
    let edit = |l: &mut Launch| {
        assert!(
            l.project == "maestro" && l.id == "MAE-1" && l.branch == "b",
            "edit got {l:?}"
        );
        l.pr = PrPane {
            number: 12,
            pane: "block:pr".into(),
        };
        Ok(())
    };
    let err = s.update_launch("maestro", "MAE-1", edit).unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::NotExist,
        "update of a missing record: {err}"
    );
    s.create_launch(&launch("maestro", "MAE-1", "b")).unwrap();
    s.update_launch("maestro", "MAE-1", edit).unwrap();
    let got = read_json(&s.launch_path("maestro", "MAE-1"));
    assert_eq!(got["pr"], json!({"number": 12, "pane": "block:pr"}));
    assert!(got.get("rex").is_none(), "zero rex pane written");
    let err = s
        .update_launch("maestro", "MAE-1", |l| {
            l.branch = "x".into();
            Err(Error::other("boom"))
        })
        .unwrap_err();
    assert_eq!(err.to_string(), "boom", "failed edit");
    let l = s.get_launch("maestro", "MAE-1").unwrap();
    assert_eq!(l.branch, "b", "record after a failed edit = {l:?}");
}

// go: internal/store TestRemoveLaunch
#[test]
fn test_remove_launch() {
    let (_home, s) = new_test_store();
    s.remove_launch("maestro", "MAE-1")
        .expect("remove missing record");
    s.create_launch(&launch("maestro", "MAE-1", "")).unwrap();
    s.remove_launch("maestro", "MAE-1").unwrap();
    let err = s.get_launch("maestro", "MAE-1").unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::NotExist,
        "get_launch after remove: {err}"
    );
}

// go: internal/store TestLaunchesListsEveryProject
#[test]
fn test_launches_lists_every_project() {
    let (_home, s) = new_test_store();
    let want = [
        launch("maestro", "MAE-2", "b2"),
        launch("workbench", "WOR-1", "w1"),
    ];
    for l in &want {
        s.create_launch(l).unwrap();
    }
    // Not records: a lock file, a temp file, a broken record.
    let dir = s.home.join(LAUNCHES_DIR).join("maestro");
    fs::write(dir.join(".MAE-2.json.tmp-1"), "{").unwrap();
    fs::write(dir.join("MAE-3.json"), "{").unwrap();
    let (got, err) = s.launches();
    assert!(
        err.as_ref()
            .is_some_and(|e| e.to_string().contains("launch record MAE-3")),
        "err = {err:?}, want the broken MAE-3 record"
    );
    assert_eq!(got, want);
}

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

// go: internal/store TestCleanupProgressRoundTrip
#[test]
fn test_cleanup_progress_round_trip() {
    let (_home, s) = new_test_store();
    s.create_launch(&launch("maestro", "MAE-1", "b")).unwrap();
    let path = s.launch_path("maestro", "MAE-1");
    assert!(
        read_json(&path).get("cleanup").is_none(),
        "zero cleanup written"
    );

    let c = Cleanup {
        tab_closed: true,
        kept: "uncommitted changes in 2 files".into(),
        ..Cleanup::default()
    };
    s.update_launch("maestro", "MAE-1", |l| {
        l.cleanup = c.clone();
        Ok(())
    })
    .unwrap();
    assert_eq!(
        read_json(&path)["cleanup"],
        json!({"tab_closed": true, "kept": "uncommitted changes in 2 files"})
    );
    assert_eq!(s.get_launch("maestro", "MAE-1").unwrap().cleanup, c);
}
