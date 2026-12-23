//! The key help that `?` shows in place of the list.

use ratatui::text::{Line, Span};

use super::text::{fit, line_width, span, width};
use super::theme::Theme;
use crate::plugin::Plugins;

/// One line of the key help: the keys and what they do.
pub(super) type Key = (&'static str, &'static str);

/// A titled group of keys.
pub(super) type Section = (&'static str, &'static [Key]);

/// A titled group of keys, the plugins' among them.
pub(super) type Group = (&'static str, Vec<(String, String)>);

/// The keys of the plugins go right after this key of this section.
const BEFORE_PLUGINS: (&str, &str) = ("List", "enter");

/// Every key of the TUI but those of the plugins, column by column. The columns sit side by side
/// when the screen is wide enough, and one under the other otherwise. Keep it in step with
/// `Model::update`, the form keys and the keys table in `docs/maestro.md`.
pub(super) static COLUMNS: [&[Section]; 2] = [
    &[(
        "List",
        &[
            ("1 2 3 4 5", "open a view"),
            ("/", "filter by project"),
            ("esc", "show all projects"),
            ("↑ ↓, k j", "select, or scroll"),
            ("n", "new task or project"),
            ("N", "new project"),
            ("enter", "launch, focus or resume"),
            ("p, o", "the PR here, on GitHub"),
            ("m", "merge the PR"),
            ("s", "put the agent to sleep"),
            ("d", "mark done, or clean up"),
            ("D", "delete task or worktree"),
            ("b, t", "to backlog, to todo"),
            ("P", "move to another project"),
            ("e", "edit the task or project"),
            ("a", "archive a project"),
            ("?", "show or hide the keys"),
            ("c", "cyber look on or off"),
            ("q, ctrl+c", "quit"),
        ],
    )],
    &[
        (
            "Forms",
            &[
                ("tab, ↓", "next field"),
                ("shift+tab, ↑", "previous field"),
                ("← →", "move the cursor"),
                ("alt+← alt+→", "move by word"),
                ("ctrl+a ctrl+e", "jump to the start, end"),
                ("backspace", "delete a character"),
                ("alt+backspace", "delete the word before"),
                ("alt+delete", "delete the word after"),
                ("enter", "create, save or apply"),
                ("ctrl+enter", "create and launch"),
                ("esc", "cancel"),
            ],
        ),
        (
            "Project and agent fields",
            &[
                ("type", "filter the projects"),
                ("← →", "pick a project, a CLI"),
            ],
        ),
        (
            "Yes or no question",
            &[("y", "yes"), ("any other key", "cancel")],
        ),
    ],
];

// Key help layout: each key line is indented under its section title, and columns side by side are
// apart by GAP.
const INDENT: &str = "  ";
const KEY_GAP: &str = "  ";
const GAP: &str = "   ";

/// Every key of the TUI, column by column: [`COLUMNS`] with a line for the key of each plugin of
/// `plugins`, in their order.
pub(super) fn columns(plugins: &Plugins) -> Vec<Vec<Group>> {
    COLUMNS
        .iter()
        .map(|sections| {
            let groups = sections.iter().map(|(title, keys)| {
                let mut lines = Vec::new();
                for (keys, does) in keys.iter() {
                    lines.push(((*keys).to_owned(), (*does).to_owned()));
                    if (*title, *keys) == BEFORE_PLUGINS {
                        lines.extend(plugins.iter().map(|p| (p.key.clone(), p.help.clone())));
                    }
                }
                (*title, lines)
            });
            groups.collect()
        })
        .collect()
}

impl Theme {
    /// The width of the key help with its columns side by side.
    pub(crate) fn help_width(&self, plugins: &Plugins) -> usize {
        let columns = columns(plugins);
        let widths = columns.iter().map(|c| self.help_column(c).1);
        widths.sum::<usize>() + width(GAP) * (columns.len() - 1)
    }

    /// The key help on a screen of the given width: its columns side by side when they fit, else
    /// one under the other with a blank line between them.
    pub(crate) fn help_lines(&self, cells: usize, plugins: &Plugins) -> Vec<Line<'static>> {
        let columns: Vec<(Vec<Line<'static>>, usize)> = columns(plugins)
            .iter()
            .map(|c| self.help_column(c))
            .collect();
        if self.help_width(plugins) > cells {
            let mut lines = Vec::new();
            for (i, (column, _)) in columns.into_iter().enumerate() {
                if i > 0 {
                    lines.push(Line::default());
                }
                lines.extend(column);
            }
            return lines;
        }
        let rows = columns.iter().map(|(c, _)| c.len()).max().unwrap_or(0);
        (0..rows)
            .map(|r| {
                let mut spans: Vec<Span<'static>> = Vec::new();
                // The blanks between the last text and the next, added only before more text.
                let mut pad = 0;
                for (i, (column, column_width)) in columns.iter().enumerate() {
                    let line = column.get(r).cloned().unwrap_or_default();
                    let used = line_width(&line);
                    if used > 0 {
                        if pad > 0 {
                            spans.push(Span::raw(" ".repeat(pad)));
                            pad = 0;
                        }
                        spans.extend(line.spans);
                    }
                    if i + 1 < columns.len() {
                        pad += column_width - used + width(GAP);
                    }
                }
                Line::from(spans)
            })
            .collect()
    }

    /// Sections one under the other, a blank line between them, with their keys lined up. Returns
    /// the lines and the width of the widest.
    fn help_column(&self, sections: &[Group]) -> (Vec<Line<'static>>, usize) {
        let key_width = sections
            .iter()
            .flat_map(|(_, keys)| keys.iter())
            .map(|(keys, _)| width(keys))
            .max()
            .unwrap_or(0);
        let mut lines = Vec::new();
        let mut widest = 0;
        for (i, (title, keys)) in sections.iter().enumerate() {
            if i > 0 {
                lines.push(Line::default());
            }
            lines.push(Line::from(span(*title, self.heading)));
            widest = widest.max(width(title));
            for (keys, does) in keys {
                let line = Line::from(vec![
                    Span::raw(INDENT),
                    span(fit(keys, key_width), self.key),
                    Span::raw(KEY_GAP),
                    span(does.clone(), self.muted),
                ]);
                widest = widest.max(line_width(&line));
                lines.push(line);
            }
        }
        (lines, widest)
    }
}
