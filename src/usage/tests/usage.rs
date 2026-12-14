//! Port of `internal/usage/usage_test.go`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;

use super::*;
use crate::usage::default_config_dir;

fn input(tokens: i64) -> Tokens {
    Tokens {
        input: tokens,
        ..Tokens::default()
    }
}

fn in_out(input: i64, output: i64) -> Tokens {
    Tokens {
        input,
        output,
        ..Tokens::default()
    }
}

// A session counts for the folder it started in, worktrees inside the repo included, with its
// subagents. A call repeated over several lines, one per content block, counts once.
// go: internal/usage TestReadSumsSessionsByFolder
#[test]
fn test_read_sums_sessions_by_folder() {
    let cfg = tempfile::tempdir().unwrap();
    let call1 = Tokens {
        input: 3,
        output: 100,
        write_1h: 1000,
        read: 20_000,
        ..Tokens::default()
    };
    let call2 = Tokens {
        input: 2,
        output: 50,
        write_5m: 10,
        read: 30_000,
        searches: 1,
        ..Tokens::default()
    };
    let sub = format!("{REPO}/sub");
    write(
        &cfg,
        "-r-maestro/s1.jsonl",
        &[
            "{\"type\":\"mode\",\"mode\":\"normal\",\"sessionId\":\"s1\"}\n".to_owned(),
            user("s1", REPO, "hello"),
            assistant("s1", REPO, "m1", "q1", OPUS, call1),
            assistant("s1", REPO, "m1", "q1", OPUS, call1), // second content block
            assistant("s1", &sub, "m2", "q2", OPUS, call2),
        ],
    );
    write(
        &cfg,
        "-r-maestro/s1/subagents/agent-a.jsonl",
        &[assistant("s1", REPO, "m3", "q3", OPUS, in_out(1, 1))],
    );
    let worktree = format!("{REPO}/.claude/worktrees/MAE-1");
    write(
        &cfg,
        "-r-maestro--claude-worktrees-MAE-1/s2.jsonl",
        &[
            user("s2", &worktree, "work"),
            assistant("s2", &worktree, "m4", "q4", OPUS, in_out(10, 10)),
        ],
    );
    write(
        &cfg,
        "-r-other/s3.jsonl",
        &[assistant("s3", OTHER, "m5", "q5", OPUS, in_out(99, 99))],
    );
    // A session started outside the repo counts for no project, even after it moves into one.
    write(
        &cfg,
        "-/s4.jsonl",
        &[
            user("s4", "/", "cd"),
            assistant("s4", REPO, "m6", "q6", OPUS, in_out(99, 99)),
        ],
    );

    let rep = read(&Reader::default(), path_of(&cfg), &[REPO]);
    let want = (2, 3 + 2 + 1 + 10, 100 + 50 + 1 + 10, 1010, 50_000, 1);
    assert_eq!(counts(&rep.dirs[REPO]), want);
    assert_eq!(counts(&rep.total), want);
    // $4 in, $20 out, $5 5-minute write, $8 1-hour write, $0.20 read per million tokens; $0.01
    // a web search.
    let want_cost =
        (16.0 * 4.0 + 161.0 * 20.0 + 10.0 * 5.0 + 1000.0 * 8.0 + 50_000.0 * 0.20) / 1e6 + 0.01;
    let got = rep.dirs[REPO].cost;
    assert!((got - want_cost).abs() < 1e-9, "cost = {got}");
}

// A session in a folder inside two of the folders asked for counts for the deeper one. Each
// folder asked for has an entry, used or not, and the total counts each session once.
// go: internal/usage TestReadCountsNestedFoldersForTheDeeper
#[test]
fn test_read_counts_nested_folders_for_the_deeper() {
    let cfg = tempfile::tempdir().unwrap();
    write(
        &cfg,
        "a/s1.jsonl",
        &[assistant("s1", "/r/a/b/c", "m1", "q1", OPUS, input(1))],
    );
    write(
        &cfg,
        "b/s2.jsonl",
        &[assistant("s2", "/r/a", "m2", "q2", OPUS, input(2))],
    );

    let rep = read(
        &Reader::default(),
        path_of(&cfg),
        &["/r/a", "/r/a/b", "/r/z"],
    );
    let got: BTreeMap<&str, _> = rep
        .dirs
        .iter()
        .map(|(d, u)| (d.as_str(), counts(u)))
        .collect();
    let want = BTreeMap::from([
        ("/r/a", (1, 2, 0, 0, 0, 0)),
        ("/r/a/b", (1, 1, 0, 0, 0, 0)),
        ("/r/z", (0, 0, 0, 0, 0, 0)),
    ]);
    assert_eq!(got, want);
    assert_eq!(counts(&rep.total), (2, 3, 0, 0, 0, 0));
}

// A resumed or forked session copies calls from another transcript: each call counts once.
// go: internal/usage TestReadCountsCopiedCallsOnce
#[test]
fn test_read_counts_copied_calls_once() {
    let cfg = tempfile::tempdir().unwrap();
    let first = assistant("s1", REPO, "m1", "q1", OPUS, input(5));
    write(&cfg, "p/s1.jsonl", std::slice::from_ref(&first));
    write(
        &cfg,
        "p/s2.jsonl",
        &[first, assistant("s2", REPO, "m2", "q2", OPUS, input(7))],
    );

    let rep = read(&Reader::default(), path_of(&cfg), &[REPO]);
    assert_eq!(counts(&rep.dirs[REPO]), (2, 12, 0, 0, 0, 0));
}

// Lines that hold no call are left out: other line types, a user line that mentions "usage", a
// broken line, a call without a message ID, and the synthetic reply of an interrupted turn,
// which uses no tokens.
// go: internal/usage TestReadSkipsLinesWithoutCalls
#[test]
fn test_read_skips_lines_without_calls() {
    let cfg = tempfile::tempdir().unwrap();
    write(
        &cfg,
        "p/s1.jsonl",
        &[
            user("s1", REPO, r#""usage": {"input_tokens": 5}"#),
            "{\"type\":\"assistant\",\"cwd\":\"/r/maestro\",\"message\":\"usage\"\n".to_owned(),
            assistant("s1", REPO, "", "q1", OPUS, input(5)),
            assistant("s1", REPO, "m2", "q2", "<synthetic>", Tokens::default()),
            json_line(&json!({
                "type": "attachment", "cwd": REPO,
                "message": {"id": "m3", "usage": {"input_tokens": 5}},
            })),
            assistant("s1", REPO, "m4", "q4", OPUS, input(1)),
        ],
    );
    let rep = read(&Reader::default(), path_of(&cfg), &[REPO]);
    let u = &rep.dirs[REPO];
    assert_eq!(counts(u), (1, 1, 0, 0, 0, 0));
    assert!(u.unpriced.is_empty(), "{:?}", u.unpriced);
}

// A later read reads the lines added since. A line not ended yet waits for its end, and a
// transcript replaced by a shorter one is read again from its start.
// go: internal/usage TestReadFollowsGrowingTranscripts
#[test]
fn test_read_follows_growing_transcripts() {
    let cfg = tempfile::tempdir().unwrap();
    let r = Reader::default();
    let path = write(
        &cfg,
        "p/s1.jsonl",
        &[assistant("s1", REPO, "m1", "q1", OPUS, input(1))],
    );
    let got = || read(&r, path_of(&cfg), &[REPO]).dirs[REPO].clone();
    assert_eq!(got().input, 1);

    let next = assistant("s1", REPO, "m2", "q2", OPUS, input(10));
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(&next.as_bytes()[..20]).unwrap();
    assert_eq!(got().input, 1, "with a partial line");
    file.write_all(&next.as_bytes()[20..]).unwrap();
    assert_eq!(got().input, 11, "with the line ended");

    write(
        &cfg,
        "p/s1.jsonl",
        &[assistant("s1", REPO, "m3", "q3", OPUS, input(100))],
    );
    assert_eq!(got().input, 100, "after a rewrite");

    fs::remove_file(&path).unwrap();
    let after = got();
    assert_eq!((after.input, after.sessions), (0, 0), "after a removal");
}

// A read stops reading a transcript of a folder it was not asked for, and a later read that asks
// for the folder reads it whole.
// go: internal/usage TestReadReadsSkippedTranscriptsWhenAsked
#[test]
fn test_read_reads_skipped_transcripts_when_asked() {
    let cfg = tempfile::tempdir().unwrap();
    let r = Reader::default();
    write(
        &cfg,
        "p/s1.jsonl",
        &[
            assistant("s1", OTHER, "m1", "q1", OPUS, input(1)),
            assistant("s1", OTHER, "m2", "q2", OPUS, input(2)),
        ],
    );
    assert_eq!(read(&r, path_of(&cfg), &[REPO]).total.input, 0);
    assert_eq!(read(&r, path_of(&cfg), &[REPO, OTHER]).dirs[OTHER].input, 3);
}

// A folder reached by a symbolic link matches the working directory that Claude Code records,
// which has the links resolved.
// go: internal/usage TestReadResolvesSymbolicLinks
#[test]
fn test_read_resolves_symbolic_links() {
    let cfg = tempfile::tempdir().unwrap();
    let real = tempfile::tempdir().unwrap();
    let real = fs::canonicalize(real.path()).map(|p| (real, p)).unwrap();
    let real_path = real.1.to_str().unwrap();
    let links = tempfile::tempdir().unwrap();
    let link = links.path().join("link");
    symlink(real_path, &link).unwrap();
    let link = link.to_str().unwrap();
    write(
        &cfg,
        "p/s1.jsonl",
        &[assistant("s1", real_path, "m1", "q1", OPUS, input(4))],
    );
    let rep = read(&Reader::default(), path_of(&cfg), &[link]);
    assert_eq!(rep.dirs[link].input, 4);
}

// A config folder without transcripts gives an empty report.
// go: internal/usage TestReadMissingConfigFolder
#[test]
fn test_read_missing_config_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let none = format!("{}/none", path_of(&tmp));
    let rep = read(&Reader::default(), &none, &[REPO]);
    assert_eq!(counts(&rep.total), (0, 0, 0, 0, 0, 0));
    assert!(rep.dirs.contains_key(REPO), "{:?}", rep.dirs);
}

// go: internal/usage TestDefaultConfigDir
#[test]
fn test_default_config_dir() {
    let cases: [(&[(&str, &str)], &str); 3] = [
        (
            &[("CLAUDE_CONFIG_DIR", "/c/claude/"), ("HOME", "/h")],
            "/c/claude",
        ),
        (&[("HOME", "/h")], "/h/.claude"),
        (&[], ""),
    ];
    for (env, want) in cases {
        let got = default_config_dir(|key| {
            env.iter()
                .find(|(k, _)| *k == key)
                .map_or_else(String::new, |(_, v)| (*v).to_owned())
        });
        assert_eq!(got, want, "{env:?}");
    }
}

// go: internal/usage TestUsageAdd
#[test]
fn test_usage_add() {
    let strings = |s: &[&str]| s.iter().map(|&m| m.to_owned()).collect::<Vec<_>>();
    let mut u = Usage {
        sessions: 1,
        input: 1,
        output: 2,
        cache_write: 3,
        cache_read: 4,
        web_searches: 5,
        cost: 1.5,
        unpriced: strings(&["b"]),
    };
    u.add(&Usage {
        sessions: 2,
        input: 10,
        output: 20,
        cache_write: 30,
        cache_read: 40,
        web_searches: 50,
        cost: 2.0,
        unpriced: strings(&["a", "b"]),
    });
    let want = Usage {
        sessions: 3,
        input: 11,
        output: 22,
        cache_write: 33,
        cache_read: 44,
        web_searches: 55,
        cost: 3.5,
        unpriced: strings(&["a", "b"]),
    };
    assert_eq!(u, want);
    assert_eq!(u.tokens(), 110);
}
