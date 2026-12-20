//! The first prompt of a task's agent.

use std::fmt::Write;

use crate::error::{Error, Result};
use crate::gotime;
use crate::store::{CONFIG_FILE, IssueRef, Task, fill_work_rules};
use crate::template;

/// The built-in work rules that `work_rules` in `config.yml` replaces: when to open a pull request,
/// how to show a page for review, the tools to open it with, and what commits must not say. maestro
/// needs none of them to follow the task. `{{maestro}}` stands for the maestro binary and `{{id}}`
/// for the task ID.
const BUILTIN_WORK_RULES: &str = include_str!("../../prompt/work-rules.md");

/// Returns the first prompt of a task's agent: the task, then the work rules. These are the branch
/// to work on, then `rules`, then the maestro commands that the agent runs to write back to the
/// task, and for an issue the rules of issues. `rules` come from [`work_rules`]. `maestro` is the
/// absolute path of the maestro binary.
pub fn prompt(t: &Task, branch: &str, maestro: &str, rules: &str) -> String {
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
    let (id, cli) = (&t.id, shell_word(maestro));
    // maestro finds the pull request by the branch.
    let _ = write!(
        b,
        "\nWork rules:\n- Work in this worktree, on the branch {branch}.\n"
    );
    if !rules.is_empty() {
        b.push_str(rules);
        b.push('\n');
    }
    let _ = write!(
        b,
        r#"- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {cli} waiting {id}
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

/// Returns the work rules of `config.yml` for the agent of task `id`, filled, for [`prompt`]: the
/// project's own (`own`), else those of every project (`every`), else the built-in ones. The
/// `{{default}}` of the project's rules stands for those of every project, or the built-in ones
/// without them, and the `{{default}}` of those of every project stands for the built-in ones.
/// `maestro` is the absolute path of the maestro binary.
///
/// The rules come without the blank lines around them. Empty rules give no rule.
pub fn work_rules(
    every: Option<&str>,
    own: Option<&str>,
    id: &str,
    maestro: &str,
) -> Result<String> {
    let maestro = shell_word(maestro);
    let builtin = template::fill(BUILTIN_WORK_RULES, &[("maestro", &maestro), ("id", id)])
        .map_err(|e| Error::other(format!("built-in work rules: {e}")))?;
    let mut rules = trim_rules(&builtin).to_owned();
    for (whose, text) in [("work_rules", every), ("work_rules of the project", own)] {
        if let Some(text) = text {
            let filled = fill_work_rules(text, &maestro, id, &rules)
                .map_err(|e| Error::other(format!("{CONFIG_FILE}: {whose}: {e}")))?;
            rules = trim_rules(&filled).to_owned();
        }
    }
    Ok(rules)
}

/// Returns `text` without the blank lines at its start and the white space at its end. The first
/// line keeps its indent.
fn trim_rules(text: &str) -> &str {
    let text = text.trim_end();
    let start = text.len() - text.trim_start().len();
    let line = text[..start].rfind('\n').map_or(0, |n| n + 1);
    &text[line..]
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
