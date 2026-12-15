//! Port of `internal/testkit/testkit_test.go`.

use super::Rex;
use crate::exec::Deadline;
use crate::rex::{Command, Pane, Tab, TabPane};

const CTX: Deadline = Deadline::NONE;

// go: internal/testkit TestFakeRexKeepsItsPanes
#[test]
fn test_fake_rex_keeps_its_panes() {
    let f = Rex::new();
    let client = f.client();
    let tmp = tempfile::tempdir().unwrap();
    let cmd = Command {
        args: vec!["true".into()],
        dir: tmp.path().to_str().unwrap().into(),
        ..Command::default()
    };

    let agent = client.open(CTX, "maestro", "MAE-1 Fix", &cmd).unwrap(); // calls 1 (ls) and 2 (new)
    let pr = client.split(CTX, &agent, "PR #12", &cmd, false).unwrap(); // call 3
    f.add_pane(&agent.session, "window:other", "block:other");
    let tab = |id: &str, panes: &[&str]| Tab {
        session: "session:2".into(),
        id: id.into(),
        label: String::new(),
        panes: panes
            .iter()
            .map(|&p| TabPane {
                id: p.to_owned(),
                label: String::new(),
            })
            .collect(),
    };
    assert_eq!(pr.id, "block:3");
    assert_eq!(
        client.tabs(CTX, &agent.session).unwrap(), // call 4
        [
            tab("window:2", &["block:2", &pr.id]),
            tab("window:other", &["block:other"]),
        ]
    );

    f.close_pane("block:2");
    let other = Pane {
        session: agent.session.clone(),
        tab: "window:other".into(),
        id: String::new(),
    };
    client.close_tab(CTX, &other).unwrap();
    assert_eq!(
        client.tabs(CTX, &agent.session).unwrap(),
        [tab("window:2", &["block:3"])]
    );
    assert_eq!(client.tabs(CTX, "session:gone").unwrap(), []);

    // A reply wins over the panes.
    f.reply(8, r#"{"session_id":"session:2","windows":[]}"#);
    assert_eq!(client.tabs(CTX, &agent.session).unwrap(), []);
}
