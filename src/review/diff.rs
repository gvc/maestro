//! Reads the unified diff that git and gh print.

/// What happened to a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change {
    #[default]
    Modified,
    Added,
    Deleted,
    Renamed,
}

/// The changes of one file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct File<'a> {
    /// The path after the change, or before it for a deleted file.
    pub path: String,
    /// The path before the change, for a renamed file. Empty otherwise.
    pub old_path: String,
    pub change: Change,
    /// The file is binary: it has no hunks.
    pub binary: bool,
    pub hunks: Vec<Hunk<'a>>,
    pub additions: usize,
    pub deletions: usize,
}

/// One changed part of a file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Hunk<'a> {
    /// The line that starts the hunk, as in `@@ -1,2 +1,3 @@ fn main() {`.
    pub header: &'a str,
    pub lines: Vec<Line<'a>>,
}

/// One line of a hunk, with its numbers in the old and the new file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Context(usize, usize, &'a str),
    Added(usize, &'a str),
    Deleted(usize, &'a str),
    /// What git says about the line before, as in `\ No newline at end of file`.
    Note(&'a str),
}

/// The lines that a hunk still holds, and the numbers of the next ones.
#[derive(Default)]
struct Rest {
    old: usize,
    new: usize,
    old_line: usize,
    new_line: usize,
}

/// Returns the files of `diff`, in its order.
pub fn parse(diff: &str) -> Vec<File<'_>> {
    let mut files: Vec<File> = Vec::new();
    let mut rest = Rest::default();
    for line in diff.lines() {
        if let Some(names) = line.strip_prefix("diff --git ")
            && rest.old == 0
            && rest.new == 0
        {
            files.push(File {
                path: path_of_both(names),
                ..File::default()
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        // The counts of the hunk header tell a deleted line "-- a/x" from the header "--- a/x".
        if rest.old > 0 || rest.new > 0 || line.starts_with('\\') {
            if let Some(hunk) = file.hunks.last_mut() {
                hunk.lines.push(rest.take(line));
                match hunk.lines.last() {
                    Some(Line::Added(..)) => file.additions += 1,
                    Some(Line::Deleted(..)) => file.deletions += 1,
                    _ => {}
                }
            }
        } else if let Some(hunk) = Rest::of_hunk(line) {
            rest = hunk;
            file.hunks.push(Hunk {
                header: line,
                lines: Vec::new(),
            });
        } else {
            file.read_header(line);
        }
    }
    files
}

impl File<'_> {
    fn read_header(&mut self, line: &str) {
        if let Some(path) = line.strip_prefix("rename from ") {
            self.change = Change::Renamed;
            self.old_path = unquote(path);
        } else if let Some(path) = line.strip_prefix("rename to ") {
            self.path = unquote(path);
        } else if line.starts_with("new file mode ") {
            self.change = Change::Added;
        } else if line.starts_with("deleted file mode ") {
            self.change = Change::Deleted;
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            self.binary = true;
        } else if let Some(path) = line
            .strip_prefix("--- ")
            .or_else(|| line.strip_prefix("+++ "))
        {
            // git ends a path that holds a space with a tab.
            let path = unquote(path.trim_end_matches('\t'));
            if let Some(path) = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")) {
                path.clone_into(&mut self.path);
            }
        }
    }
}

impl Rest {
    /// Reads `@@ -<line>[,<count>] +<line>[,<count>] @@`.
    fn of_hunk(line: &str) -> Option<Rest> {
        let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
        let (old, new) = ranges.split_once(" +")?;
        let range = |r: &str| -> Option<(usize, usize)> {
            match r.split_once(',') {
                Some((line, count)) => Some((line.parse().ok()?, count.parse().ok()?)),
                None => Some((r.parse().ok()?, 1)),
            }
        };
        let ((old_line, old), (new_line, new)) = (range(old)?, range(new)?);
        Some(Rest {
            old,
            new,
            old_line,
            new_line,
        })
    }

    fn take<'a>(&mut self, line: &'a str) -> Line<'a> {
        let (old, new) = (self.old_line, self.new_line);
        match line.as_bytes().first() {
            Some(b'\\') => return Line::Note(line),
            Some(b'+') => {
                self.new = self.new.saturating_sub(1);
                self.new_line += 1;
                return Line::Added(new, &line[1..]);
            }
            Some(b'-') => {
                self.old = self.old.saturating_sub(1);
                self.old_line += 1;
                return Line::Deleted(old, &line[1..]);
            }
            _ => {}
        }
        self.old = self.old.saturating_sub(1);
        self.new = self.new.saturating_sub(1);
        self.old_line += 1;
        self.new_line += 1;
        // Some tools drop the space of an empty line.
        Line::Context(old, new, line.strip_prefix(' ').unwrap_or(line))
    }
}

/// Returns the path in `a/<path> b/<path>`, the names of a `diff --git` line, when both are the
/// same. They differ only for a renamed file, which names its paths on lines of their own.
fn path_of_both(names: &str) -> String {
    if names.starts_with('"') {
        // A quoted name holds no bare quote, so the first one after the start ends it.
        let end = names.find("\" ").map_or(names.len(), |i| i + 1);
        let path = unquote(&names[..end]);
        return path.strip_prefix("a/").unwrap_or(&path).to_owned();
    }
    let half = names.len() / 2;
    match (names.get(..half), names.get(half + 1..)) {
        (Some(a), Some(b)) if a.get(2..) == b.get(2..) => a.get(2..).unwrap_or(a).to_owned(),
        _ => names.to_owned(),
    }
}

/// Returns the path that git wrote as `path`: git puts a path with special characters in quotes,
/// with C escapes.
fn unquote(path: &str) -> String {
    let Some(quoted) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.to_owned();
    };
    let mut out = Vec::with_capacity(quoted.len());
    let mut bytes = quoted.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(d @ b'0'..=b'7') => {
                let mut code = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(d) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) {
                        code = code * 8 + u32::from(d - b'0');
                    }
                }
                out.push(code as u8);
            }
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b) => out.push(b),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
