//! Key presses, named as the Go TUI's library named them (`alt+backspace`, `shift+tab`).

use std::io::Read;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// One key press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// The name the update function matches on: the typed text, or `ctrl+a`, `enter`, `up`.
    pub name: String,
    /// The text the key types; empty for a key that types none.
    pub text: String,
}

impl Key {
    fn named(mods: KeyModifiers, base: &str) -> Key {
        let mut name = String::new();
        for (flag, prefix) in [
            (KeyModifiers::CONTROL, "ctrl+"),
            (KeyModifiers::ALT, "alt+"),
            (KeyModifiers::SHIFT, "shift+"),
            (KeyModifiers::META, "meta+"),
            (KeyModifiers::HYPER, "hyper+"),
            (KeyModifiers::SUPER, "super+"),
        ] {
            if mods.contains(flag) {
                name.push_str(prefix);
            }
        }
        name.push_str(base);
        Key {
            name,
            text: String::new(),
        }
    }

    /// The key that types `c` with no modifier.
    pub fn typed(c: char) -> Key {
        let text = c.to_string();
        let name = if c == ' ' {
            "space".into()
        } else {
            text.clone()
        };
        Key { name, text }
    }

    /// The key of a terminal event, or `None` for a release or a key the TUI has no name for.
    pub fn from_event(e: KeyEvent) -> Option<Key> {
        if e.kind == KeyEventKind::Release {
            return None;
        }
        let mods = e.modifiers;
        let base = match e.code {
            KeyCode::Char(c) => {
                if (mods - KeyModifiers::SHIFT).is_empty() {
                    let shifted = mods.contains(KeyModifiers::SHIFT) && c.is_lowercase();
                    let c = if shifted {
                        c.to_uppercase().next().unwrap_or(c)
                    } else {
                        c
                    };
                    return Some(Key::typed(c));
                }
                let shift = if c.is_uppercase() {
                    KeyModifiers::SHIFT
                } else {
                    KeyModifiers::NONE
                };
                let base = match c {
                    ' ' => "space".into(),
                    c => c.to_lowercase().to_string(),
                };
                return Some(Key::named(mods | shift, &base));
            }
            KeyCode::Up => "up",
            KeyCode::Down => "down",
            KeyCode::Left => "left",
            KeyCode::Right => "right",
            KeyCode::Enter => "enter",
            KeyCode::Esc => "esc",
            KeyCode::Tab => "tab",
            KeyCode::BackTab => return Some(Key::named(mods | KeyModifiers::SHIFT, "tab")),
            KeyCode::Backspace => "backspace",
            KeyCode::Delete => "delete",
            KeyCode::Home => "home",
            KeyCode::End => "end",
            KeyCode::PageUp => "pgup",
            KeyCode::PageDown => "pgdown",
            KeyCode::Insert => "insert",
            KeyCode::F(n) => return Some(Key::named(mods, &format!("f{n}"))),
            _ => return None,
        };
        Some(Key::named(mods, base))
    }
}

/// Reads key presses from input that is not a terminal, such as a pipe, until it ends or `send`
/// returns false.
pub(crate) fn read_stream(mut input: impl Read, mut send: impl FnMut(Key) -> bool) {
    let mut buf = [0; 1024];
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        for key in parse(&buf[..n]) {
            if !send(key) {
                return;
            }
        }
    }
}

/// The key presses of the bytes a terminal sends, as far as piped input needs them.
pub(crate) fn parse(data: &[u8]) -> Vec<Key> {
    let text = String::from_utf8_lossy(data);
    let mut keys = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let named = |base| Key::named(KeyModifiers::NONE, base);
        keys.push(match c {
            '\r' => named("enter"),
            '\t' => named("tab"),
            '\u{7f}' => named("backspace"),
            '\u{1b}' => match chars.next_if_eq(&'[').and_then(|_| chars.next()) {
                Some('A') => named("up"),
                Some('B') => named("down"),
                Some('C') => named("right"),
                Some('D') => named("left"),
                _ => named("esc"),
            },
            '\u{1}'..='\u{1a}' => Key::named(
                KeyModifiers::CONTROL,
                &char::from(b'a' + c as u8 - 1).to_string(),
            ),
            c if c.is_control() => continue,
            c => Key::typed(c),
        });
    }
    keys
}
