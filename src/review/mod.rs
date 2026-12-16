//! Renders a pull request as one HTML page to read beside the task list, or inside the web page: the agent's explainer,
//! the description and the diff.
//!
//! scena shows the page, so it names nothing outside itself: scena refuses a page with an address
//! in a link. An `id` with `data-scena-anchor` is a place that a scena comment can name.

mod diff;
pub(crate) mod markdown;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::gh;
use crate::store::{Comment, Look};
use diff::{Change, File, Line};

const CSS: &str = include_str!("page.css");
const CYBER_CSS: &str = include_str!("cyber.css");
/// The cells of the gauge of a file in the cyber look.
const GAUGE_WIDTH: usize = 5;

/// The most bytes of HTML for the diff of the page. scena takes a page of up to 5 MiB.
const DIFF_LIMIT: usize = 4 << 20;
/// The most bytes of HTML for the diff of one file.
const FILE_LIMIT: usize = 512 << 10;
/// A file with more changed lines starts folded.
const FOLD_LINES: usize = 500;

/// Lock files start folded: a tool writes them.
const LOCK_FILES: [&str; 8] = [
    "Cargo.lock",
    "Gemfile.lock",
    "bun.lock",
    "go.sum",
    "package-lock.json",
    "pnpm-lock.yaml",
    "poetry.lock",
    "yarn.lock",
];

/// Returns the page of pull request `pr`. `comments` are the comments of its task: those that name
/// the pull request explain it. `diff` is its unified diff, or why there is none.
pub fn page(pr: &gh::Detail, comments: &[Comment], diff: Result<&str, &str>, look: Look) -> String {
    let mut b = String::new();
    let title = escape(&pr.title);
    // Writing to a String cannot fail.
    let _ = write!(
        b,
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>#{} {title}</title>\n",
        pr.number
    );
    // A page without its diff is never ready, so the next look tries again.
    if diff.is_ok() {
        let _ = writeln!(b, "{}", stamp(&pr.pr(), comments, look));
    }
    let cyber = match look {
        Look::Cyber => CYBER_CSS,
        Look::Plain => "",
    };
    let _ = write!(
        b,
        "<style>\n{CSS}{cyber}</style>\n</head>\n<body>\n<header>\n"
    );
    let _ = write!(
        b,
        "<p class=\"meta\"><span class=\"number\">#{}</span> · {} · {} → {}</p>\n<h1>{title}</h1>\n\
         <p class=\"meta\">{} in {} · by {} · {}</p>\n</header>\n",
        pr.number,
        state(pr),
        escape(&pr.head_ref_name),
        escape(&pr.base_ref_name),
        stat(pr.additions, pr.deletions, look),
        count(pr.changed_files, "file"),
        escape(&pr.author.login),
        escape(&pr.url),
    );

    let explainer: Vec<&Comment> = comments.iter().filter(|c| explains(c, &pr.url)).collect();
    if !explainer.is_empty() {
        b.push_str(
            "<section id=\"explainer\" class=\"explainer prose\" data-scena-anchor>\n\
             <h2>In short</h2>\n",
        );
        for c in &explainer {
            if explainer.len() > 1 {
                let time = c.time.strftime("%b %d, %H:%M");
                let _ = writeln!(b, "<p class=\"meta\">{time}</p>");
            }
            b.push_str(&markdown::to_html(&shorten(&c.text, &pr.url, pr.number)));
        }
        b.push_str("</section>\n");
    }
    if !pr.body.trim().is_empty() {
        // Without an explainer, the description explains the change.
        let open = if explainer.is_empty() { " open" } else { "" };
        let _ = write!(
            b,
            "<details id=\"description\" class=\"description\" data-scena-anchor{open}>\n\
             <summary>Description</summary>\n<div class=\"prose\">\n{}</div>\n</details>\n",
            markdown::to_html(&pr.body)
        );
    }

    match diff {
        Ok(diff) => files(&mut b, &diff::parse(diff), look),
        Err(why) => {
            let _ = writeln!(
                b,
                "<p class=\"note\">No diff: {}. See {}/files.</p>",
                escape(why),
                escape(&pr.url)
            );
        }
    }
    b.push_str("</body>\n</html>\n");
    b
}

/// Where the page takes its light colors: when the system is light.
const LIGHT_QUERY: &str = "@media (prefers-color-scheme: light)";

/// Returns `page` with its dark or its light colors, whatever the system has.
pub fn in_mode(page: &str, dark: bool) -> String {
    let query = if dark { "@media not all" } else { "@media all" };
    // The style comes before any text of the pull request but the title, which holds no tag.
    let style = page
        .split_once("<style>")
        .and_then(|(head, rest)| Some((head, rest.split_once("</style>")?)));
    match style {
        Some((head, (style, rest))) => {
            let style = style.replace(LIGHT_QUERY, query);
            format!("{head}<style>{style}</style>{rest}")
        }
        None => page.into(),
    }
}

/// Reports whether `page` still shows pull request `pr` as it is: it holds the diff, and neither
/// `pr` nor the comments that explain it changed since, nor the look of the pages. An edit of the
/// description alone does not show in `pr`, so it goes unseen.
pub fn is_current(page: &str, pr: &gh::Pr, comments: &[Comment], look: Look) -> bool {
    // Only maestro writes a tag: the page escapes the text of the pull request.
    !pr.head_ref_oid.is_empty() && page.contains(&stamp(pr, comments, look))
}

/// Returns the tag that says what a page was made from. A new Rust version may hash in another
/// way. Pages then get made once more.
fn stamp(pr: &gh::Pr, comments: &[Comment], look: Look) -> String {
    let mut h = DefaultHasher::new();
    pr.hash(&mut h);
    for c in comments.iter().filter(|c| explains(c, &pr.url)) {
        (c.time.timestamp(), &c.text).hash(&mut h);
    }
    // Plain pages made before there were looks stay current.
    if look == Look::Cyber {
        "cyber".hash(&mut h);
    }
    format!("<meta name=\"review-of\" content=\"{:016x}\">", h.finish())
}

/// Writes the list of `files`, then the diff of each.
fn files(b: &mut String, files: &[File], look: Look) {
    if files.is_empty() {
        b.push_str("<p class=\"note\">The diff is empty.</p>\n");
        return;
    }
    let mut used = HashSet::new();
    let ids: Vec<String> = files.iter().map(|f| file_id(&f.path, &mut used)).collect();
    b.push_str("<nav aria-label=\"Files\">\n<ul>\n");
    for (f, id) in files.iter().zip(&ids) {
        let _ = writeln!(
            b,
            "<li><a href=\"#{id}\">{}</a> {}</li>",
            escape(&f.path),
            stat(f.additions, f.deletions, look)
        );
    }
    b.push_str("</ul>\n</nav>\n");

    let mut left = DIFF_LIMIT;
    for (f, id) in files.iter().zip(&ids) {
        let name = f.path.rsplit('/').next().unwrap_or_default();
        let folded = f.additions + f.deletions > FOLD_LINES || LOCK_FILES.contains(&name);
        let path = match f.change {
            Change::Renamed => format!("{} → {}", escape(&f.old_path), escape(&f.path)),
            _ => escape(&f.path),
        };
        let word = match f.change {
            Change::Modified => "",
            Change::Added => "<span class=\"word\">new</span> ",
            Change::Deleted => "<span class=\"word\">deleted</span> ",
            Change::Renamed => "<span class=\"word\">renamed</span> ",
        };
        let _ = writeln!(
            b,
            "<details id=\"{id}\" class=\"file\" data-scena-anchor{}>\n\
             <summary><span class=\"path\">{path}</span> {word}{}</summary>",
            if folded { "" } else { " open" },
            stat(f.additions, f.deletions, look)
        );
        let start = b.len();
        file(b, f, left.min(FILE_LIMIT));
        left = left.saturating_sub(b.len() - start);
        b.push_str("</details>\n");
    }
}

/// Writes the hunks of `f` in at most `limit` bytes or so: it stops at the first line past them.
fn file(b: &mut String, f: &File, limit: usize) {
    if f.hunks.is_empty() {
        let note = if f.binary {
            "Binary file."
        } else {
            "No changed lines."
        };
        let _ = writeln!(b, "<p class=\"note\">{note}</p>");
        return;
    }
    let start = b.len();
    let lines: usize = f.hunks.iter().map(|h| h.lines.len()).sum();
    let mut shown = 0;
    b.push_str(
        "<table class=\"diff\">\n<colgroup><col class=\"n\"><col class=\"n\"><col></colgroup>\n",
    );
    'hunks: for h in &f.hunks {
        let _ = writeln!(
            b,
            "<tr class=\"hunk\"><td colspan=\"3\">{}</td></tr>",
            escape(h.header)
        );
        for line in &h.lines {
            let text = match line {
                Line::Context(_, _, text)
                | Line::Added(_, text)
                | Line::Deleted(_, text)
                | Line::Note(text) => text,
            };
            if b.len() - start + text.len() > limit {
                break 'hunks;
            }
            shown += 1;
            // The numbers come from CSS, so a copy of the lines leaves them out.
            let _ = match line {
                Line::Context(old, new, _) => {
                    write!(b, "<tr><td data-n=\"{old}\"><td data-n=\"{new}\"><td> ")
                }
                Line::Added(new, _) => {
                    write!(b, "<tr class=\"add\"><td><td data-n=\"{new}\"><td>+")
                }
                Line::Deleted(old, _) => {
                    write!(b, "<tr class=\"del\"><td data-n=\"{old}\"><td><td>-")
                }
                Line::Note(_) => write!(b, "<tr class=\"hunk\"><td><td><td>"),
            };
            b.push_str(&escape(text));
            b.push('\n');
        }
    }
    b.push_str("</table>\n");
    if shown < lines {
        let _ = writeln!(
            b,
            "<p class=\"note\">Too large: {} more not shown.</p>",
            count(lines - shown, "line")
        );
    }
}

fn state(pr: &gh::Detail) -> &'static str {
    match pr.state.as_str() {
        gh::STATE_MERGED => "merged",
        gh::STATE_CLOSED => "closed",
        _ if pr.is_draft => "draft",
        _ => "open",
    }
}

/// The count of changed lines. The cyber look adds a gauge of how many are new.
fn stat(additions: usize, deletions: usize, look: Look) -> String {
    let gauge = match look {
        Look::Cyber => gauge(additions, deletions),
        Look::Plain => String::new(),
    };
    format!(
        "<span class=\"stat\"><span class=\"plus\">+{additions}</span> \
         <span class=\"minus\">−{deletions}</span>{gauge}</span>"
    )
}

/// The share of new and deleted lines in [`GAUGE_WIDTH`] cells. Each kind with lines has a cell, and
/// a file with no changed lines has blank cells.
fn gauge(additions: usize, deletions: usize) -> String {
    let all = additions + deletions;
    let new = match (additions, deletions) {
        (0, _) => 0,
        (_, 0) => GAUGE_WIDTH,
        _ => ((additions * GAUGE_WIDTH + all / 2) / all).clamp(1, GAUGE_WIDTH - 1),
    };
    let cells: String = (0..GAUGE_WIDTH)
        .map(|i| match i {
            _ if all == 0 => "<i></i>",
            i if i < new => "<i class=\"plus\"></i>",
            _ => "<i class=\"minus\"></i>",
        })
        .collect();
    format!(" <span class=\"gauge\" aria-hidden=\"true\">{cells}</span>")
}

fn count(n: usize, what: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{n} {what}{s}")
}

/// Returns the ID of the section of the file at `path`. It is the same on every version of the
/// page, as scena asks of an anchor.
fn file_id(path: &str, used: &mut HashSet<String>) -> String {
    let slug: String = path
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let id = format!("file-{slug}");
    let mut unique = id.clone();
    for n in 2.. {
        if used.insert(unique.clone()) {
            break;
        }
        unique = format!("{id}-{n}");
    }
    unique
}

/// Returns the places in `text` that name the pull request at `url`, and not one whose number
/// starts with the same digits.
fn places<'a>(text: &'a str, url: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(url)
        .map(|(i, _)| i)
        .filter(move |i| !text[i + url.len()..].starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether `c` explains the pull request at `url`: it names it, and the user's agent wrote it. On an
/// issue, other people comment too.
fn explains(c: &Comment, url: &str) -> bool {
    c.author.is_empty() && !url.is_empty() && places(&c.text, url).next().is_some()
}

/// Returns `text` with `#<number>` in place of `url`.
fn shorten(text: &str, url: &str, number: i64) -> String {
    let mut out = String::new();
    let mut end = 0;
    for i in places(text, url) {
        let _ = write!(out, "{}#{number}", &text[end..i]);
        end = i + url.len();
    }
    out.push_str(&text[end..]);
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
