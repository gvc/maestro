//! Ports of `internal/store/store_test.go`.

use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::thread;
use std::time::SystemTime;

use jiff::SignedDuration;
use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::error::ErrorKind;
use crate::store::{CONFIG_FILE, Status, home, load_config};

// go: internal/store TestHome
#[test]
fn test_home() {
    for (name, env, want) in [
        (
            "override",
            vec![("MAESTRO_HOME", "/tmp/mh/"), ("HOME", "/Users/u")],
            Some("/tmp/mh"),
        ),
        (
            "default",
            vec![("HOME", "/Users/u")],
            Some("/Users/u/.maestro"),
        ),
        ("none", vec![], None),
    ] {
        let env: HashMap<&str, &str> = env.into_iter().collect();
        let got = home(|k| env.get(k).copied().unwrap_or_default().to_owned());
        match (got, want) {
            (Ok(got), Some(want)) => assert_eq!(got, Path::new(want), "{name}"),
            (Err(_), None) => {}
            (got, want) => panic!("{name}: home() = {got:?}; want {want:?}"),
        }
    }
}

// go: internal/store TestCreateAllocatesIDs
#[test]
fn test_create_allocates_ids() {
    let (_home, s) = new_test_store();
    let dir = s.home.join(PROJECTS_DIR).join("maestro");
    fs::create_dir_all(&dir).unwrap();
    // A file with another prefix does not count toward MAE numbers.
    fs::write(dir.join("OLD-40.md"), "---\ntitle: old\n---\n").unwrap();
    let first = s
        .create(
            &maestro_project(),
            "First task",
            "Line one.\nLine two.",
            Status::Todo,
        )
        .unwrap();
    let second = s
        .create(
            &maestro_project(),
            "Second: with colon",
            "",
            Status::Backlog,
        )
        .unwrap();
    assert_eq!((first.id.as_str(), second.id.as_str()), ("MAE-1", "MAE-2"));
    let want = "---\ntitle: First task\nstatus: todo\nproject: maestro\ncreated: 2026-12-08T18:30:00-03:00\n---\n\nLine one.\nLine two.\n";
    assert_eq!(s.task_path("maestro", "MAE-1"), dir.join("MAE-1.md"));
    assert_eq!(
        String::from_utf8(read_file(&dir.join("MAE-1.md"))).unwrap(),
        want
    );
    let got = s.get("MAE-2").unwrap();
    assert_eq!(got.title, "Second: with colon");
    assert_eq!(got.status, Status::Backlog);
    assert_eq!(got.project, "maestro");
    assert_eq!(got.created, Some(fixed_now()));
}

// go: internal/store TestCreateRejectsBadInput
#[test]
fn test_create_rejects_bad_input() {
    let (_home, s) = new_test_store();
    for (title, status) in [
        ("", Status::Todo),
        ("two\nlines", Status::Todo),
        ("ok", Status::Other("started".into())),
    ] {
        assert!(
            s.create(&maestro_project(), title, "", status.clone())
                .is_err(),
            "create({title:?}, {status}) succeeded; want error"
        );
    }
}

// go: internal/store TestRoundTripKeepsBytes
#[test]
fn test_round_trip_keeps_bytes() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    let before = read_file(&path);

    // Writing the same status back leaves every byte as it was.
    s.set_status("MAE-7", Status::Todo).unwrap();
    assert_eq!(
        read_file(&path),
        before,
        "same-status write changed the file"
    );

    // A status change rewrites only the status line.
    s.set_status("MAE-7", Status::InProgress).unwrap();
    let want = replace_once(&before, "status: todo\n", "status: in-progress\n");
    assert_eq!(read_file(&path), want);
}

// go: internal/store TestAddComment
#[test]
fn test_add_comment() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    let before = read_file(&path);

    s.add_comment("MAE-7", "\nPR ready: https://example.test/pr/1\n\n")
        .unwrap();
    let tail = "\n### 2026-12-08T18:30:00-03:00\n\nPR ready: https://example.test/pr/1\n";
    let mut want = before.clone();
    want.extend_from_slice(tail.as_bytes());
    assert_eq!(read_file(&path), want);
    let task = s.get("MAE-7").unwrap();
    let last = task.comments.last().unwrap();
    assert_eq!(task.comments.len(), 3, "comments = {:?}", task.comments);
    assert_eq!(last.text, "PR ready: https://example.test/pr/1");
    assert_eq!(last.time, fixed_now());
}

// go: internal/store TestAddCommentCreatesSection
#[test]
fn test_add_comment_creates_section() {
    let (_home, s) = new_test_store();
    let task = s
        .create(&maestro_project(), "No comments yet", "", Status::Todo)
        .unwrap();
    s.add_comment(&task.id, "first").unwrap();
    s.add_comment(&task.id, "second").unwrap();
    let got = String::from_utf8(read_file(&s.task_path("maestro", &task.id))).unwrap();
    let want_tail = "---\n\n## Comments\n\n### 2026-12-08T18:30:00-03:00\n\nfirst\n\n### 2026-12-08T18:30:00-03:00\n\nsecond\n";
    assert!(
        got.ends_with(want_tail),
        "file:\n{got}\nwant suffix\n{want_tail}"
    );
    assert_eq!(
        got.matches("## Comments").count(),
        1,
        "comments heading repeated:\n{got}"
    );
}

// go: internal/store TestAddCommentRejectsEmpty
#[test]
fn test_add_comment_rejects_empty() {
    let (_home, s) = new_test_store();
    let task = s.create(&maestro_project(), "t", "", Status::Todo).unwrap();
    assert!(
        s.add_comment(&task.id, " \n\t").is_err(),
        "empty comment accepted"
    );
}

// go: internal/store TestConcurrentCommentsOnOneTask
#[test]
fn test_concurrent_comments_on_one_task() {
    let (_home, s) = new_test_store();
    let task = s
        .create(&maestro_project(), "Busy task", "", Status::InProgress)
        .unwrap();
    const N: usize = 20;
    let results: Vec<_> = thread::scope(|scope| {
        let mut handles: Vec<_> = (0..N)
            .map(|i| {
                let (s, id) = (&s, &task.id);
                scope.spawn(move || s.add_comment(id, &format!("comment {i:02}")))
            })
            .collect();
        // A status change races with the comments and must not drop any of them.
        handles.push(scope.spawn(|| s.set_status(&task.id, Status::Done)));
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for result in results {
        result.unwrap();
    }
    let got = s.get(&task.id).unwrap();
    assert_eq!(got.comments.len(), N);
    assert_eq!(got.status, Status::Done);
    let raw = String::from_utf8(got.raw).unwrap();
    for i in 0..N {
        assert!(
            raw.contains(&format!("comment {i:02}\n")),
            "comment {i:02} missing"
        );
    }
}

// go: internal/store TestFindErrors
#[test]
fn test_find_errors() {
    let (_home, s) = new_test_store();
    put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    put_fixture(&s, "other", "MAE-7", "hand-written.md");
    put_fixture(&s, "other", "OTH-1", "hand-written.md");

    for (id, want) in [
        ("MAE-99", ErrorKind::NotFound),
        ("mae-7", ErrorKind::InvalidId),
        ("MAE-07", ErrorKind::InvalidId),
        ("../MAE-7", ErrorKind::InvalidId),
        ("MAE-7", ErrorKind::Ambiguous),
    ] {
        let err = s.find(id).unwrap_err();
        assert_eq!(err.kind(), want, "find({id:?}) error = {err}");
    }
    let (_, project) = s.find("OTH-1").unwrap();
    assert_eq!(project, "other");
}

// go: internal/store TestFindWithNoProjectsDir
#[test]
fn test_find_with_no_projects_dir() {
    let (_home, s) = new_test_store();
    let err = s.find("MAE-1").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound, "find on empty home: {err}");
}

// go: internal/store TestList
#[test]
fn test_list() {
    let (_home, s) = new_test_store();
    let other = Project {
        name: "other".into(),
        repo: "/other".into(),
        prefix: "OTH".into(),
        ..Project::default()
    };
    for _ in 0..10 {
        s.create(&maestro_project(), "m", "", Status::Todo).unwrap();
    }
    s.create(&other, "o", "", Status::Backlog).unwrap();
    let bad = s.home.join(PROJECTS_DIR).join("maestro/MAE-50.md");
    fs::write(&bad, "no front matter\n").unwrap();
    let (tasks, err) = s.list();
    let err = err.expect("list error = None; want one naming MAE-50");
    assert!(
        err.to_string().contains("MAE-50"),
        "list error = {err}; want one naming MAE-50"
    );
    let ids: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ids.join(" "),
        "MAE-1 MAE-2 MAE-3 MAE-4 MAE-5 MAE-6 MAE-7 MAE-8 MAE-9 MAE-10 OTH-1"
    );
}

// go: internal/store TestWriteKeepsPermissionsAndLeavesNoTempFiles
#[test]
fn test_write_keeps_permissions_and_leaves_no_temp_files() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    s.set_status("MAE-7", Status::Done).unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "mode = {mode:o}; want 600");
    for entry in fs::read_dir(path.parent().unwrap()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!name.contains(".tmp-"), "temp file left behind: {name}");
    }
}

// go: internal/store TestLoadConfigMissing
#[test]
fn test_load_config_missing() {
    let home = tempfile::tempdir().unwrap();
    let err = load_config(home.path(), "/Users/u").unwrap_err();
    assert_eq!(
        err.kind(),
        ErrorKind::NotExist,
        "load_config on empty home: {err}"
    );
}

// go: internal/store TestLoadConfig
#[test]
fn test_load_config() {
    let home = tempfile::tempdir().unwrap();
    let cfg = "projects:\n  maestro:\n    repo: ~/code/maestro\n";
    fs::write(home.path().join(CONFIG_FILE), cfg).unwrap();
    let got = load_config(home.path(), "/Users/u").unwrap();
    let p = got.project("maestro").expect("project(maestro) missing");
    assert_eq!(p.repo, "/Users/u/code/maestro");
    assert_eq!(p.prefix, "MAE");
}

// go: internal/store TestSetStatusDoneWritesTheDoneTime
#[test]
fn test_set_status_done_writes_the_done_time() {
    let (_home, mut s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    let before = read_file(&path);

    s.set_status("MAE-7", Status::Done).unwrap();
    let want = replace_once(&before, "status: todo\n", "status: done\n");
    let want = replace_once(
        &want,
        "label: Bug   # extra keys stay untouched\n---\n",
        "label: Bug   # extra keys stay untouched\ndone: 2026-12-08T18:30:00-03:00\n---\n",
    );
    assert_eq!(read_file(&path), want);
    let task = s.get("MAE-7").unwrap();
    assert_eq!(task.done, Some(fixed_now()));

    // Done again, later: the task keeps the time it first became done.
    let later = fixed_now()
        .checked_add(SignedDuration::from_hours(1))
        .unwrap();
    s.now = Some(Arc::new(move || later.clone()));
    s.set_status("MAE-7", Status::Done).unwrap();
    assert_eq!(read_file(&path), want, "done twice");

    // Out of done and back: the done line gets the new time. Out of done, the old line stays and
    // means nothing.
    s.set_status("MAE-7", Status::InProgress).unwrap();
    assert_eq!(s.get("MAE-7").unwrap().done, None, "in progress");
    s.set_status("MAE-7", Status::Done).unwrap();
    let got = String::from_utf8(read_file(&path)).unwrap();
    assert!(
        got.contains("\ndone: 2026-12-08T19:30:00-03:00\n") && got.matches("\ndone:").count() == 1,
        "done again:\n{got}"
    );
}

// go: internal/store TestDoneTaskWithoutDoneKeyUsesTheFileTime
#[test]
fn test_done_task_without_done_key_uses_the_file_time() {
    let (_home, s) = new_test_store();
    let path = put_fixture(&s, "maestro", "MAE-7", "hand-written.md");
    let data = replace_once(&read_file(&path), "status: todo\n", "status: done\n");
    fs::write(&path, data).unwrap();
    let mtime = date(2026, 12, 5)
        .at(9, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::try_from(mtime.timestamp()).unwrap())
        .unwrap();
    let (tasks, err) = s.list();
    assert!(err.is_none(), "list error = {err:?}");
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].done, Some(mtime), "want the file time");
}
