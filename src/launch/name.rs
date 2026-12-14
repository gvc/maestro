//! The names a launch makes: the worktree path, the branch and the tab label.

use crate::filepath;

/// The directory, inside a project repository, that holds the task worktrees. Claude Code's own
/// `--worktree` uses it too.
pub const WORKTREES_DIR: &str = ".claude/worktrees";

/// Returns the path of the worktree of task `id` in `repo`.
pub fn worktree_path(repo: &str, id: &str) -> String {
    filepath::join(&[repo, WORKTREES_DIR, id])
}

/// Slug lengths, in bytes of the ASCII slug.
const MAX_TITLE_SLUG: usize = 40;
const MAX_USER_SLUG: usize = 20;

/// Stands for a title with no ASCII letter or digit in a branch name.
const EMPTY_TITLE_SLUG: &str = "task";

/// Returns the name a task's branch starts from: `<user>/<title slug>`, all lower case, as in
/// `dev/launch-a-task`. The task ID stays out, because reviewers see the branch on the pull
/// request. An empty user slug drops the `<user>/` part; an empty title slug becomes `task`. The
/// name is not unique: a launch adds `-2`, `-3` and so on when it is taken.
pub fn branch_name(user: &str, title: &str) -> String {
    let mut name = slug(title, MAX_TITLE_SLUG);
    if name.is_empty() {
        name = EMPTY_TITLE_SLUG.to_owned();
    }
    let user = slug(user, MAX_USER_SLUG);
    if user.is_empty() {
        name
    } else {
        format!("{user}/{name}")
    }
}

/// Turns a common accented Latin letter into plain ASCII.
fn fold_accent(c: char) -> Option<&'static str> {
    Some(match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'é' | 'è' | 'ê' | 'ë' => "e",
        'í' | 'ì' | 'î' | 'ï' => "i",
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => "o",
        'ú' | 'ù' | 'û' | 'ü' => "u",
        'ç' => "c",
        'ñ' => "n",
        'ß' => "ss",
        _ => return None,
    })
}

/// Returns the words of `s`, lower case, ASCII letters and digits only, joined with `-`. It keeps
/// whole words while they fit in `max` bytes; a first word longer than `max` is cut.
fn slug(s: &str, max: usize) -> String {
    let mut folded = String::with_capacity(s.len());
    // One rune to one rune, as Go's strings.ToLower.
    for c in s.chars().filter_map(|c| c.to_lowercase().next()) {
        match fold_accent(c) {
            Some(plain) => folded.push_str(plain),
            None => folded.push(c),
        }
    }
    let mut out = String::new();
    let words = folded
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| !w.is_empty());
    for w in words {
        if out.is_empty() {
            out.push_str(&w[..w.len().min(max)]);
            continue;
        }
        if out.len() + 1 + w.len() > max {
            break;
        }
        out.push('-');
        out.push_str(w);
    }
    out
}

/// The most runes of the task title in a tab label.
pub(crate) const MAX_TAB_TITLE: usize = 40;

/// Returns the label of the Rex tab of a task: its ID and title, the title cut to 40 runes. Runs
/// of spaces and control characters become one space.
pub fn tab_label(id: &str, title: &str) -> String {
    let words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    let mut title = words.join(" ");
    if title.chars().count() > MAX_TAB_TITLE {
        let cut: String = title.chars().take(MAX_TAB_TITLE - 1).collect();
        title = format!("{}…", cut.trim());
    }
    if title.is_empty() {
        id.to_owned()
    } else {
        format!("{id} {title}")
    }
}
