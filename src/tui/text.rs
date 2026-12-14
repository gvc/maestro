//! Cell widths, truncation and styled lines.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) const ELLIPSIS: &str = "…";

/// The number of terminal cells `s` takes.
pub(crate) fn width(s: &str) -> usize {
    s.graphemes(true).map(UnicodeWidthStr::width).sum()
}

/// The number of terminal cells `line` takes.
pub(crate) fn line_width(line: &Line) -> usize {
    line.spans.iter().map(|s| width(&s.content)).sum()
}

/// A span of `s` in `style`.
pub(crate) fn span(s: impl Into<String>, style: Style) -> Span<'static> {
    Span::styled(s.into(), style)
}

/// Cuts `line` to `max` cells, ending it with an ellipsis in the style of the cut text.
pub(crate) fn truncate_line(line: Line<'static>, max: usize) -> Line<'static> {
    if line_width(&line) <= max {
        return line;
    }
    let mut room = max.saturating_sub(width(ELLIPSIS));
    let mut spans = Vec::new();
    for s in line.spans {
        let w = width(&s.content);
        if w <= room {
            room -= w;
            spans.push(s);
            continue;
        }
        let mut kept = String::new();
        for g in s.content.graphemes(true) {
            let w = UnicodeWidthStr::width(g);
            if w > room {
                break;
            }
            room -= w;
            kept.push_str(g);
        }
        if max > 0 {
            kept.push_str(ELLIPSIS);
        }
        spans.push(Span::styled(kept, s.style));
        break;
    }
    Line::from(spans)
}

/// Cuts `s` to `max` cells, ending it with an ellipsis.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    truncate_line(Line::from(s.to_string()), max)
        .spans
        .into_iter()
        .map(|s| s.content.into_owned())
        .collect()
}

/// Cuts `s` to `cells` cells, then pads it with spaces to exactly `cells`.
pub(crate) fn fit(s: &str, cells: usize) -> String {
    let mut s = truncate(s, cells);
    s.push_str(&" ".repeat(cells.saturating_sub(width(&s))));
    s
}

/// Replaces control characters with spaces, so text from task files cannot move the cursor or
/// restyle the screen.
pub(crate) fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The first line of `s` that is not blank, trimmed.
pub(crate) fn first_line(s: &str) -> &str {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}
