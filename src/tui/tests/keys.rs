//! Key names, as Bubble Tea's `KeyPressMsg.String` gave them to the Go TUI.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::tui::Key;
use crate::tui::key::parse;

fn name(code: KeyCode, mods: KeyModifiers) -> (String, String) {
    let k = Key::from_event(KeyEvent::new(code, mods)).unwrap();
    (k.name, k.text)
}

#[test]
fn test_key_names() {
    use KeyCode::{BackTab, Backspace, Char, Delete, Enter, Esc, Left, Tab, Up};
    let none = KeyModifiers::NONE;
    let (alt, ctrl, shift) = (
        KeyModifiers::ALT,
        KeyModifiers::CONTROL,
        KeyModifiers::SHIFT,
    );
    let cases = [
        (Char('a'), none, "a", "a"),
        (Char('N'), shift, "N", "N"),
        (Char('n'), shift, "N", "N"),
        (Char('?'), shift, "?", "?"),
        (Char(' '), none, "space", " "),
        (Char('a'), ctrl, "ctrl+a", ""),
        (Char('b'), alt, "alt+b", ""),
        (Char('B'), alt | shift, "alt+shift+b", ""),
        (Backspace, none, "backspace", ""),
        (Backspace, alt, "alt+backspace", ""),
        (Delete, alt, "alt+delete", ""),
        (Left, alt, "alt+left", ""),
        (Tab, none, "tab", ""),
        (BackTab, shift, "shift+tab", ""),
        (Enter, none, "enter", ""),
        (Enter, shift, "shift+enter", ""),
        (Enter, ctrl, "ctrl+enter", ""),
        (Esc, none, "esc", ""),
        (Up, none, "up", ""),
    ];
    for (code, mods, want, text) in cases {
        assert_eq!(
            name(code, mods),
            (want.into(), text.into()),
            "{code:?} {mods:?}"
        );
    }
}

#[test]
fn test_key_release_is_no_press() {
    let release = KeyEvent::new_with_kind(
        KeyCode::Char('a'),
        KeyModifiers::NONE,
        KeyEventKind::Release,
    );
    assert_eq!(Key::from_event(release), None);
}

#[test]
fn test_piped_input_keys() {
    let names: Vec<String> = parse(b"qN \r\t\x03\x7f\x1b[A\x1b")
        .into_iter()
        .map(|k| k.name)
        .collect();
    assert_eq!(
        names,
        [
            "q",
            "N",
            "space",
            "enter",
            "tab",
            "ctrl+c",
            "backspace",
            "up",
            "esc"
        ]
    );
}
