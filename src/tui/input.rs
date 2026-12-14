//! A text field with a cursor. Its value is one line of text; [`Input::boxed`] wraps it on screen.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::text::{ELLIPSIS, truncate};

#[derive(Clone, Debug, Default)]
pub(crate) struct Input {
    pub value: String,
    /// The cursor: a byte offset into `value`, at the start of a grapheme or at the end.
    pub pos: usize,
    /// The first grapheme on screen when [`Input::layout`] shows the value on one line and it is
    /// wider than its field. It moves only as far as the cursor needs, so the text holds still
    /// while the cursor moves inside the field.
    pub start: usize,
    /// The first line on screen when [`Input::boxed`] wraps the value into more lines than its
    /// field shows. It moves the same way as `start`.
    pub top: usize,
}

/// One grapheme of a field's value: its byte range and its width in columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Grapheme {
    pub start: usize,
    pub end: usize,
    pub width: usize,
}

/// Splits `s` the way the screen measures it.
pub(crate) fn graphemes(s: &str) -> Vec<Grapheme> {
    s.grapheme_indices(true)
        .map(|(start, g)| Grapheme {
            start,
            end: start + g.len(),
            width: g.width(),
        })
        .collect()
}

/// One wrapped line of a field: the graphemes from `start` to `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
}

/// Splits the graphemes `gs` of `s` into lines of at most `width` columns. A line breaks after the
/// last space that fits. Spaces that reach past the end stay on the line, so the next line starts
/// with a word. A word wider than the line breaks where it reaches the end. Every line holds at
/// least one grapheme, but the last line is empty when spaces at the end of the text broke the
/// line: the cursor then waits at the start of the next line.
pub(crate) fn wrap(s: &str, gs: &[Grapheme], width: usize) -> Vec<Span> {
    let space = |i: usize| &s[gs[i].start..gs[i].end] == " ";
    let mut lines = Vec::new();
    // brk is just after the last space on the line.
    let (mut from, mut col, mut brk, mut i) = (0, 0, None, 0);
    while i < gs.len() {
        if col + gs[i].width <= width || i == from {
            col += gs[i].width;
            if space(i) {
                brk = Some(i + 1);
            }
            i += 1;
            continue;
        }
        let mut end = i;
        if space(i) {
            while end < gs.len() && space(end) {
                end += 1;
            }
        } else if let Some(brk) = brk.filter(|b| *b > from) {
            end = brk;
        }
        lines.push(Span { start: from, end });
        (from, col, brk, i) = (end, 0, None, end);
    }
    lines.push(Span {
        start: from,
        end: gs.len(),
    });
    lines
}

/// Whether a Unicode word segment is a word: it holds a letter or a digit, so spaces and
/// punctuation are skipped.
fn is_word(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

impl Input {
    /// Puts `s` at the cursor and moves the cursor after it.
    pub fn insert(&mut self, s: &str) {
        self.value.insert_str(self.pos, s);
        self.pos += s.len();
    }

    /// Removes the grapheme before the cursor.
    pub fn delete_back(&mut self) {
        let prev = self.prev();
        self.value.replace_range(prev..self.pos, "");
        self.pos = prev;
    }

    /// Removes the text from where [`Input::word_left`] stops to the cursor.
    pub fn delete_word_back(&mut self) {
        let end = self.pos;
        self.word_left();
        self.value.replace_range(self.pos..end, "");
    }

    /// Removes the text from the cursor to where [`Input::word_right`] stops.
    pub fn delete_word_forward(&mut self) {
        let start = self.pos;
        self.word_right();
        self.value.replace_range(start..self.pos, "");
        self.pos = start;
    }

    pub fn home(&mut self) {
        self.pos = 0;
    }

    pub fn end(&mut self) {
        self.pos = self.value.len();
    }

    /// Moves the cursor back one grapheme.
    pub fn left(&mut self) {
        self.pos = self.prev();
    }

    /// Moves the cursor forward one grapheme.
    pub fn right(&mut self) {
        self.pos = graphemes(&self.value)
            .iter()
            .find(|g| g.end > self.pos)
            .map_or(self.value.len(), |g| g.end);
    }

    /// The start of the grapheme before the cursor, or 0.
    fn prev(&self) -> usize {
        graphemes(&self.value)
            .iter()
            .take_while(|g| g.start < self.pos)
            .last()
            .map_or(0, |g| g.start)
    }

    /// Moves the cursor to the start of the word it is in, else of the word before it.
    pub fn word_left(&mut self) {
        self.pos = self
            .value
            .split_word_bound_indices()
            .take_while(|(at, _)| *at < self.pos)
            .filter(|(_, w)| is_word(w))
            .last()
            .map_or(0, |(at, _)| at);
    }

    /// Moves the cursor to the end of the word it is in, else of the word after it.
    pub fn word_right(&mut self) {
        self.pos = self
            .value
            .split_word_bound_indices()
            .find(|(at, w)| at + w.len() > self.pos && is_word(w))
            .map_or(self.value.len(), |(at, w)| at + w.len());
    }

    /// Fits the field into `width` columns, with one more column after them for the cursor at the
    /// end of the text. Returns the text on screen, with "…" where text is hidden, the cursor
    /// column, and the first grapheme on screen: `start`, moved back while the text to the end
    /// still fits and moved just enough to keep the cursor on screen.
    pub fn layout(&self, width: usize) -> (String, usize, usize) {
        let gs = graphemes(&self.value);
        let n = gs.len();
        let mut cols = vec![0; n + 1]; // cols[i]: width of the graphemes before i
        for (i, g) in gs.iter().enumerate() {
            cols[i + 1] = cols[i] + g.width;
        }
        // The grapheme under the cursor.
        let c = gs.iter().position(|g| g.start >= self.pos).unwrap_or(n);
        // Whether graphemes s to e fit, with "…" for each hidden side.
        let fits = |s: usize, e: usize| {
            cols[e] - cols[s] + usize::from(s > 0) + usize::from(e < n) <= width
        };

        let mut s = self.start.min(n);
        while s > 0 && fits(s - 1, n) {
            s -= 1;
        }
        s = s.min(c);
        while s < c && !fits(s, (c + 1).min(n)) {
            s += 1;
        }
        let mut e = n;
        if !fits(s, n) {
            e = s;
            while e < n && fits(s, e + 1) {
                e += 1;
            }
        }

        let byte_at = |i: usize| gs.get(i).map_or(self.value.len(), |g| g.start);
        let mut shown = self.value[byte_at(s)..byte_at(e)].to_string();
        let mut x = cols[c] - cols[s];
        if s > 0 {
            shown.insert_str(0, ELLIPSIS);
            x += 1;
        }
        if e < n {
            shown.push_str(ELLIPSIS);
        }
        (shown, x, s)
    }

    /// Wraps the field into lines of at most `width` columns, with one more column after them for
    /// the cursor, and shows at most `rows` of them. Returns the lines on screen, with "…" before
    /// the first one when lines are hidden above and after the last one when lines are hidden
    /// below; the cursor column and row among them; and the first line on screen: `top`, moved
    /// back while the lines to the end still fit and moved just enough to keep the cursor on
    /// screen.
    pub fn boxed(&self, width: usize, rows: usize) -> (Vec<String>, usize, usize, usize) {
        let rows = rows.max(1);
        let gs = graphemes(&self.value);
        let lines = wrap(&self.value, &gs, width);
        let byte_at = |i: usize| gs.get(i).map_or(self.value.len(), |g| g.start);
        // The grapheme under the cursor.
        let c = gs
            .iter()
            .position(|g| g.start >= self.pos)
            .unwrap_or(gs.len());
        // The cursor line: the last one that starts at or before c.
        let k = lines.iter().rposition(|l| l.start <= c).unwrap_or(0);

        let top = self.top.min(lines.len().saturating_sub(rows));
        let top = top.min(k).max((k + 1).saturating_sub(rows));
        let end = (top + rows).min(lines.len());
        let mut shown = Vec::new();
        for (i, l) in lines.iter().enumerate().take(end).skip(top) {
            let mut text = self.value[byte_at(l.start)..byte_at(l.end)]
                .trim_end_matches(' ')
                .to_string();
            if i == top && top > 0 {
                text.insert_str(0, ELLIPSIS);
            }
            if i == end - 1 && end < lines.len() {
                text.push_str(ELLIPSIS);
            }
            shown.push(truncate(&text, width + 1));
        }

        let mut x: usize = gs[lines[k].start..c].iter().map(|g| g.width).sum();
        if k == top && top > 0 {
            x += 1;
        }
        (shown, x.min(width), k - top, top)
    }
}
