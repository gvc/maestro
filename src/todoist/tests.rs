use std::time::Duration;

use super::*;
use crate::testkit::todoist::{TOKEN, Todoist};

const SOON: Duration = Duration::from_secs(20);

#[test]
fn any_text_reaches_todoist() {
    let hub = Todoist::new(&["P1"]);
    let text = "\"quotes\" \\ back\n\n\ttab & = % é 漢\r\u{1}";
    let args = json!({"content": text, "project_id": "P1", "description": ""});
    let (add, temp) = Command::making("item_add", args);
    let commands = [add];
    let client = hub.client();
    let answer = client.sync(Deadline::after(SOON), FULL, &commands).unwrap();
    answer.check(&commands).unwrap();
    assert_eq!(answer.items[0].content, text);
    assert_eq!(answer.temp_id_mapping[&temp], answer.items[0].id);
    assert_eq!(answer.user.id, "100");
}

#[test]
fn a_command_without_a_result_failed() {
    let commands = [Command::new("item_update", json!({"id": "x"}))];
    let err = Answer::default().check(&commands).unwrap_err();
    assert_eq!(err.to_string(), "todoist item_update: no result");
}

#[test]
fn a_list_is_read_to_its_end() {
    let hub = Todoist::new(&["P1"]);
    for i in 0..5 {
        let at = format!("2026-12-0{}T10:00:00Z", i + 1);
        let done = json!({"checked": true, "completed_at": at});
        hub.add("P1", &format!("Task {i}"), done);
    }
    let (since, until) = ("2026-12-02T00:00:00Z", "2026-12-08T00:00:00Z");
    let done = hub
        .client()
        .completed(Deadline::after(SOON), "P1", since, until)
        .unwrap();
    assert_eq!(done.len(), 4);
    assert!(done.iter().all(|i| i.checked));
}

#[test]
fn the_projects_of_a_token_are_listed_by_name() {
    let hub = Todoist::new(&["P2", "P1"]);
    let deadline = Deadline::after(SOON);
    let (user, projects) = hub.client().account(deadline, TOKEN).unwrap();
    assert_eq!(user.full_name, "Guila");
    let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Project P1", "Project P2"]);
}

#[test]
fn a_program_reads_more_than_a_pipe_holds() {
    let input = vec![b'x'; 1 << 20];
    let mut cat = Process::new("cat");
    let out = exec::output_with_input(&mut cat, Deadline::after(SOON), input.clone()).unwrap();
    assert_eq!(out.stdout, input);
    // One that reads nothing ends as usual.
    let mut quiet = Process::new("true");
    let out = exec::output_with_input(&mut quiet, Deadline::after(SOON), input).unwrap();
    assert!(out.status.success());
}
