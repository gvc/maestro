//! The first prompt of a task's agent.

use std::fmt::Write;

use crate::gotime;
use crate::store::{IssueRef, Task};

/// Returns the first prompt of a task's agent: the task, then the work rules. `maestro` is the
/// absolute path of the maestro binary, which the agent runs to write back to the task.
pub fn prompt(t: &Task, branch: &str, maestro: &str) -> String {
    let mut b = task_text(t);
    let (id, cli) = (&t.id, shell_word(maestro));
    let _ = write!(
        b,
        r#"
Work rules:
- Work in this worktree, on the branch {branch}.
- Open a pull request only when you are asked for new work, such as a code or docs change. Open at most one pull request for this task.
- For a question, a review or an investigation, answer without a pull request. Write the answer as an HTML page outside this worktree and show it for review.
- To show a page, a document or another artifact for review, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Markdown files meant to be committed are not for review: commit them.
- When you write a page for scena, use the scena skill with --taste index, its Swiss look, unless the task or the user asks for another taste or look.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser. With both commands, open the review with scena open --no-browser --json <file>, then open its launcher_url with terminal-browser new-tab.
- Commits and the pull request must not show that maestro tracks this work. Keep the task ID and the maestro commands out of their titles, messages, description and comments: write "Fix the login redirect", not "Fix the login redirect ({id})".
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {cli} waiting {id}
- When you finish a checklist item, tick it: {cli} check {id} <item number>
- When the pull request is open, comment a short summary with its link: {cli} comment {id} "<summary and link>"
  (or pipe the text into {cli} comment {id})
  The user reads this summary above the diff. Say what changes, why, and what to check first. After a later push, comment what it changes, with the link again.
- After each of these comments, run this: {cli} review {id}
  It makes the page that the user reads in maestro, with your summary, the description and the diff of the pull request, so that it is ready to open. Run it again when you change the title or the description. Do not open this page or make another one for the pull request.
"#
    );
    if let Some(issue) = &t.issue {
        b.push_str(&issue_rules(issue));
    }
    b
}

/// Returns the first prompt of the agent of a task of the built-in project, which works in the
/// empty folder `folder`, with no git: the task, then rules for a quick answer in the agent's tab.
/// `maestro` is the absolute path of the maestro binary.
pub fn temp_prompt(t: &Task, folder: &str, maestro: &str) -> String {
    let mut b = task_text(t);
    let (id, cli) = (&t.id, shell_word(maestro));
    let _ = write!(
        b,
        r#"
Work rules:
- This is a quick task in an empty folder of its own: {folder}. It is not a git repository. Make no commit and open no pull request.
- Answer here, in this terminal, as plain text. Write an HTML page or another document only when the user asks for one.
- Keep the files you make in this folder, unless the user names another place. maestro deletes the folder when the user marks the task done.
- To show a page or a document that the user asks for, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Use the scena skill with --taste index, its Swiss look, unless the user asks for another taste or look.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser.
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {cli} waiting {id}
- When you finish a checklist item, tick it: {cli} check {id} <item number>
"#
    );
    b
}

/// Returns the task as the first prompt gives it: its ID, project and title, then its
/// description, numbered checklist and comments.
fn task_text(t: &Task) -> String {
    let mut b = format!(
        "Work on task {} of the project {}: {}\n",
        t.id, t.project, t.title
    );
    // Writing to a String cannot fail.
    if !t.description.is_empty() {
        let _ = write!(b, "\n{}\n", t.description);
    }
    if !t.checklist.is_empty() {
        b.push_str("\nChecklist:\n");
        for (i, item) in t.checklist.iter().enumerate() {
            let mark = if item.done { "x" } else { " " };
            let _ = writeln!(b, "{}. [{mark}] {}", i + 1, item.text);
        }
    }
    if !t.comments.is_empty() {
        b.push_str("\nComments:\n");
        for c in &t.comments {
            let time = gotime::format_rfc3339(&c.time);
            let by = match c.author.as_str() {
                "" => String::new(),
                login => format!(", by {login}"),
            };
            let _ = write!(b, "\n{time}{by}:\n{}\n", c.text);
        }
    }
    b
}

/// Returns the work rules of a task that is a GitHub issue.
fn issue_rules(issue: &IssueRef) -> String {
    let IssueRef { number, url, .. } = issue;
    let link = if issue.in_repo {
        format!(
            "Put \"Fixes #{number}\" in the description of the pull request, so that its merge closes the issue."
        )
    } else {
        "It is in another repository, so do not name it in commits or in the pull request.".into()
    };
    format!(
        "- This task is the GitHub issue {url}. {link}\n\
         - Your comments on the task are comments on that issue, and other people read them. Write them for teammates: name neither maestro nor its commands.\n"
    )
}

/// Returns `s` as one shell word: unchanged when it holds only safe characters, else
/// single-quoted.
pub(crate) fn shell_word(s: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "/._-+:@".contains(c);
    if !s.is_empty() && s.chars().all(safe) {
        return s.to_owned();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}
