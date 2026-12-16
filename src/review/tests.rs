//! Tests of the review page.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::diff::Hunk;
use super::markdown::{to_html, to_html_with_links};
use super::*;

const URL: &str = "https://github.com/o/r/pull/2";

fn detail() -> gh::Detail {
    gh::Detail {
        number: 2,
        state: gh::STATE_OPEN.into(),
        url: URL.into(),
        title: "Keep <next> on redirect".into(),
        body: "## Summary\n\nWhy it changed.\n".into(),
        base_ref_name: "main".into(),
        head_ref_name: "dev/fix".into(),
        head_ref_oid: "0123abcd".into(),
        author: gh::Author {
            login: "dev".into(),
        },
        additions: 2,
        deletions: 1,
        changed_files: 1,
        ..gh::Detail::default()
    }
}

fn comment(minute: i8, text: &str) -> Comment {
    Comment {
        time: date(2026, 12, 15)
            .at(9, minute, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap(),
        author: String::new(),
        text: text.into(),
    }
}

const DIFF: &str = r#"diff --git a/src/a.rs b/src/a.rs
index 111..222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -3,4 +3,5 @@ fn main() {
 keep
--- a/trap
-gone
+++ b/trap
+<new> & "more"
+
 last
\ No newline at end of file
diff --git a/old name.txt b/new name.txt
similarity index 100%
rename from old name.txt
rename to new name.txt
diff --git a/logo.png b/logo.png
new file mode 100644
Binary files /dev/null and b/logo.png differ
diff --git "a/caf\303\251.md" "b/caf\303\251.md"
deleted file mode 100644
--- "a/caf\303\251.md"
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/run me.sh b/run me.sh
old mode 100644
new mode 100755
"#;

#[test]
fn page_is_current_until_the_pull_request_changes() {
    let explainer = comment(0, &format!("Keeps ?next=. {URL}"));
    let comments = [explainer.clone()];
    let html = page(&detail(), &comments, Ok(DIFF), Look::Plain);
    let pr = detail().pr();
    assert!(is_current(&html, &pr, &comments, Look::Plain));

    let changed = |change: fn(&mut gh::Pr)| {
        let mut pr = detail().pr();
        change(&mut pr);
        pr
    };
    for pr in [
        changed(|pr| pr.head_ref_oid = "4567cdef".into()),
        changed(|pr| pr.base_ref_name = "next".into()),
        changed(|pr| pr.state = gh::STATE_MERGED.into()),
        changed(|pr| pr.is_draft = true),
        changed(|pr| pr.title = "Fix it".into()),
    ] {
        assert!(!is_current(&html, &pr, &comments, Look::Plain), "{pr:?}");
    }

    // A comment that does not name the pull request is not on the page.
    let other = comment(1, "Started.");
    assert!(is_current(
        &html,
        &pr,
        &[explainer.clone(), other],
        Look::Plain
    ));
    let second = comment(1, &format!("Renames it. {URL}"));
    assert!(!is_current(&html, &pr, &[explainer, second], Look::Plain));
}

#[test]
fn page_without_a_diff_or_a_head_is_not_current() {
    let html = page(&detail(), &[], Err("HTTP 502"), Look::Plain);
    assert!(!is_current(&html, &detail().pr(), &[], Look::Plain));

    let mut headless = detail();
    headless.head_ref_oid = String::new();
    let html = page(&headless, &[], Ok(DIFF), Look::Plain);
    assert!(!is_current(&html, &headless.pr(), &[], Look::Plain));
}

#[test]
fn diff_is_parsed() {
    let files = diff::parse(DIFF);
    let names: Vec<(&str, Change, usize, usize)> = files
        .iter()
        .map(|f| (f.path.as_str(), f.change, f.additions, f.deletions))
        .collect();
    assert_eq!(
        names,
        [
            ("src/a.rs", Change::Modified, 3, 2),
            ("new name.txt", Change::Renamed, 0, 0),
            ("logo.png", Change::Added, 0, 0),
            ("café.md", Change::Deleted, 0, 1),
            ("run me.sh", Change::Modified, 0, 0),
        ]
    );
    // The changed lines that look like file headers are lines.
    assert_eq!(
        files[0].hunks,
        [Hunk {
            header: "@@ -3,4 +3,5 @@ fn main() {",
            lines: vec![
                Line::Context(3, 3, "keep"),
                Line::Deleted(4, "-- a/trap"),
                Line::Deleted(5, "gone"),
                Line::Added(4, "++ b/trap"),
                Line::Added(5, "<new> & \"more\""),
                Line::Added(6, ""),
                Line::Context(6, 7, "last"),
                Line::Note("\\ No newline at end of file"),
            ],
        }]
    );
    assert_eq!(files[1].old_path, "old name.txt");
    assert!(files[2].binary);
    assert_eq!(diff::parse(""), []);
}

#[test]
fn page_shows_the_explainer_the_description_and_the_diff() {
    let comments = [
        comment(1, "An unrelated note."),
        comment(2, &format!("Opened {URL}. Keeps `next`.")),
        comment(3, "See https://github.com/o/r/pull/21 for the rest."),
    ];
    let html = page(&detail(), &comments, Ok(DIFF), Look::Plain);
    for part in [
        "<title>#2 Keep &lt;next&gt; on redirect</title>",
        "#2</span> · open · dev/fix → main",
        "<p>Opened #2. Keeps <code>next</code>.</p>",
        "data-scena-anchor>\n<summary>Description</summary>",
        "<h4>Summary</h4>",
        "<a href=\"#file-src-a-rs\">src/a.rs</a>",
        "<details id=\"file-src-a-rs\" class=\"file\" data-scena-anchor open>",
        "<tr class=\"add\"><td><td data-n=\"5\"><td>+&lt;new&gt; &amp; &quot;more&quot;\n",
        "<tr class=\"del\"><td data-n=\"5\"><td><td>-gone\n",
        "old name.txt → new name.txt",
        "<p class=\"note\">Binary file.</p>",
        "<p class=\"note\">No changed lines.</p>",
    ] {
        assert!(html.contains(part), "no {part:?} in {html}");
    }
    // Only the comment that names this PR explains it, and one needs no time.
    assert!(!html.contains("unrelated") && !html.contains("the rest"));
    assert!(!html.contains("Dec 15"));
}

#[test]
fn page_dates_each_of_several_notes() {
    let comments = [comment(2, &format!("Opened {URL}")), comment(9, URL)];
    let html = page(&detail(), &comments, Ok(DIFF), Look::Plain);
    assert!(html.contains("Dec 15, 09:02") && html.contains("Dec 15, 09:09"));
}

#[test]
fn page_without_an_explainer_opens_the_description() {
    let html = page(&detail(), &[], Ok(""), Look::Plain);
    assert!(html.contains("class=\"description\" data-scena-anchor open>"));
    assert!(!html.contains("In short"));
    assert!(html.contains("The diff is empty."));

    let bare = gh::Detail {
        body: " \n".into(),
        is_draft: true,
        ..detail()
    };
    let html = page(
        &bare,
        &[],
        Err("gh pr diff: HTTP 406 <too large>"),
        Look::Plain,
    );
    assert!(html.contains("#2</span> · draft · "));
    assert!(!html.contains("Description"));
    assert!(html.contains(&format!(
        "No diff: gh pr diff: HTTP 406 &lt;too large&gt;. See {URL}/files."
    )));
}

/// Returns the diff of a new file at `path` with `lines` lines of `width` characters.
fn new_file(path: &str, lines: usize, width: usize) -> String {
    let line = format!("+{}\n", "x".repeat(width));
    format!(
        "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{lines} @@\n{}",
        line.repeat(lines)
    )
}

#[test]
fn large_and_generated_files_start_folded() {
    let diff = [
        new_file("a.rs", FOLD_LINES, 1),
        new_file("b.rs", FOLD_LINES + 1, 1),
        new_file("web/pnpm-lock.yaml", 1, 1),
    ]
    .concat();
    let html = page(&detail(), &[], Ok(&diff), Look::Plain);
    let open = |id: &str| {
        html.contains(&format!(
            "id=\"{id}\" class=\"file\" data-scena-anchor open>"
        ))
    };
    assert!(open("file-a-rs"));
    assert!(!open("file-b-rs") && !open("file-web-pnpm-lock-yaml"));
}

#[test]
fn page_stays_under_the_limit_of_scena() {
    // One line alone is too long, one file has too many lines, and the files together are too much.
    let mut diff = new_file("min.js", 1, FILE_LIMIT + 1);
    for n in 0..12 {
        diff.push_str(&new_file(&format!("{n}.txt"), 10_000, 80));
    }
    let html = page(&detail(), &[], Ok(&diff), Look::Plain);
    assert!(html.len() < 5 << 20, "{} bytes", html.len());
    assert!(html.contains("Too large: 1 line more not shown."));
    assert!(html.contains("Too large: 10000 lines more not shown."));
    assert!(html.contains("<a href=\"#file-11-txt\">"));
}

#[test]
fn file_ids_differ() {
    let mut used = HashSet::new();
    let ids = ["a/b.rs", "a-b.rs", "a b-rs"].map(|p| file_id(p, &mut used));
    assert_eq!(ids, ["file-a-b-rs", "file-a-b-rs-2", "file-a-b-rs-3"]);
}

#[test]
fn markdown_names_no_address_in_a_link() {
    for (text, want) in [
        (
            "[docs](https://x.y/z) and <https://x.y>",
            "<p>docs (https://x.y/z) and https://x.y</p>\n",
        ),
        ("[below](#part)", "<p>below</p>\n"),
        (
            "![Screen](https://x.y/a.png)",
            "<p>image: Screen (https://x.y/a.png)</p>\n",
        ),
    ] {
        assert_eq!(to_html(text), want);
    }
}

#[test]
fn markdown_drops_html_but_keeps_placeholders() {
    for (text, want) in [
        (
            "maestro new <project> <title> [-]",
            "<p>maestro new &lt;project&gt; &lt;title&gt; [-]</p>\n",
        ),
        ("a<br>b <kbd>p</kbd> <!-- no -->", "<p>a<br />\nb p </p>\n"),
        (
            "<details>\n<summary>More</summary>\n\nText\n\n</details>\n",
            "<p>\nMore\n</p>\n<p>Text</p>\n",
        ),
        ("<!-- a template\nsays this -->\n\nText", "<p>Text</p>\n"),
        (
            "<script>alert(1)</script>",
            "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>\n",
        ),
        ("a < b", "<p>a &lt; b</p>\n"),
    ] {
        assert_eq!(to_html(text), want, "{text:?}");
    }
}

#[test]
fn the_cyber_look_changes_the_style_and_not_the_facts() {
    let comments = [comment(0, &format!("Keeps ?next=. {URL}"))];
    let plain = page(&detail(), &comments, Ok(DIFF), Look::Plain);
    let cyber = page(&detail(), &comments, Ok(DIFF), Look::Cyber);
    assert!(cyber.contains(CYBER_CSS) && !plain.contains(CYBER_CSS));
    assert!(
        cyber.contains(CSS),
        "the cyber style stands on the plain one"
    );

    // Each page is current in its own look alone, so a switch makes the next one.
    let pr = detail().pr();
    for (html, look, other) in [
        (&plain, Look::Plain, Look::Cyber),
        (&cyber, Look::Cyber, Look::Plain),
    ] {
        assert!(is_current(html, &pr, &comments, look), "{look:?}");
        assert!(!is_current(html, &pr, &comments, other), "{look:?}");
    }

    // The diff is the same, and without the gauges so is the rest of the body.
    let body = |html: &str| {
        let mut b = html.split_once("<body>").unwrap().1.to_string();
        while let Some(at) = b.find(" <span class=\"gauge\"") {
            let end = at + b[at..].find("</span>").unwrap() + "</span>".len();
            b.replace_range(at..end, "");
        }
        b
    };
    assert_eq!(body(&cyber), body(&plain));
    assert!(cyber.contains("gauge") && !body(&plain).contains("gauge"));
}

#[test]
fn a_gauge_shows_each_kind_of_change() {
    let cells = |additions, deletions| {
        let html = gauge(additions, deletions);
        let count = |cell: &str| html.matches(cell).count();
        (
            count("<i class=\"plus\">"),
            count("<i class=\"minus\">"),
            count("<i>"),
        )
    };
    assert_eq!(cells(0, 0), (0, 0, 5));
    assert_eq!(cells(3, 0), (5, 0, 0));
    assert_eq!(cells(0, 3), (0, 5, 0));
    assert_eq!(cells(50, 50), (3, 2, 0));
    // One line among many still has a cell.
    assert_eq!(cells(900, 1), (4, 1, 0));
    assert_eq!(cells(1, 900), (1, 4, 0));
}

#[test]
fn only_the_agent_explains_the_pull_request() {
    let pr = detail();
    let mine = comment(1, &format!("Adds the key. {}", pr.url));
    let theirs = Comment {
        author: "ana".into(),
        ..comment(2, &format!("I do not like {}", pr.url))
    };
    let alone = page(&pr, std::slice::from_ref(&mine), Ok(DIFF), Look::Plain);
    assert!(alone.contains("In short") && alone.contains("Adds the key."));
    let both = page(&pr, &[mine, theirs], Ok(DIFF), Look::Plain);
    assert_eq!(both, alone, "a comment of another person changes the page");
}

#[test]
fn markdown_with_links_opens_web_addresses_only() {
    let link = |address: &str, text: &str| {
        format!("<a href=\"{address}\" target=\"_blank\" rel=\"noreferrer\">{text}</a>")
    };
    let cases = [
        (
            "[a *b*](https://x.y/?a=1&b=2)",
            link("https://x.y/?a=1&amp;b=2", "a <em>b</em>"),
        ),
        ("<https://x.y>", link("https://x.y", "https://x.y")),
        (
            "(https://x.y/a_b_c).",
            format!("({}).", link("https://x.y/a_b_c", "https://x.y/a_b_c")),
        ),
        (
            "![shot](https://x.y/a.png)",
            link("https://x.y/a.png", "shot"),
        ),
        ("[a](javascript:alert(1))", "a (javascript:alert(1))".into()),
        ("`https://x.y`", "<code>https://x.y</code>".into()),
        ("a <b & https://", "a &lt;b &amp; https://".into()),
    ];
    for (text, want) in cases {
        assert_eq!(
            to_html_with_links(text),
            format!("<p>{want}</p>\n"),
            "{text}"
        );
    }
    let quoted = to_html_with_links("https://x.y/\" onclick=\"a");
    assert!(!quoted.contains("\" onclick=\"a"), "{quoted}");
}

#[test]
fn a_page_takes_the_mode_it_is_given() {
    let pr = gh::Detail {
        body: "@media (prefers-color-scheme: light)".into(),
        ..gh::Detail::default()
    };
    // The cyber look has light colors of its own.
    for (look, styles) in [(Look::Plain, 1), (Look::Cyber, 2)] {
        let page = page(&pr, &[], Ok(""), look);
        let dark = in_mode(&page, true);
        assert_eq!(dark.matches("@media not all {").count(), styles, "{look:?}");
        let light = in_mode(&page, false);
        assert_eq!(light.matches("@media all {").count(), styles, "{look:?}");
        assert!(dark.contains("<p>@media (prefers-color-scheme: light)</p>"));
    }
}
