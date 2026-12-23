//! Text with `{{name}}` placeholders: the prompts and the rules of the plugins.

/// Fills the placeholders of `text`. `values` are pairs of a name and its value, which replaces
/// `{{name}}`. `flags` are pairs of a name and whether it is on: the text between `{{#name}}` and
/// `{{/name}}` stays when it is, and that between `{{^name}}` and `{{/name}}` when it is not.
///
/// Any other placeholder is an error, and so are a `{{` without its `}}` and a section without its
/// end. A value is not filled again, so it may hold `{{`.
pub(crate) fn fill(
    text: &str,
    values: &[(&str, &str)],
    flags: &[(&str, bool)],
) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    // The sections that the text is in: each one's tag, and whether its text shows.
    let mut sections: Vec<(&str, bool)> = Vec::new();
    let shows = |sections: &[(&str, bool)]| sections.iter().all(|(_, on)| *on);
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        if shows(&sections) {
            out.push_str(&rest[..open]);
        }
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("}}") else {
            return Err("{{ without }}".into());
        };
        let tag = &inside[..close];
        rest = &inside[close + 2..];
        let unknown = || {
            format!(
                "unknown placeholder {{{{{tag}}}}}: use {}",
                names(values, flags)
            )
        };
        if let Some(name) = tag.strip_prefix('/') {
            match sections.pop() {
                Some((start, _)) if start[1..] == *name => {}
                _ => return Err(format!("{{{{{tag}}}}} ends no section")),
            }
        } else if let Some(name) = tag.strip_prefix(['#', '^']) {
            let (_, on) = flags.iter().find(|(n, _)| *n == name).ok_or_else(unknown)?;
            sections.push((tag, *on == tag.starts_with('#')));
        } else {
            let (_, value) = values.iter().find(|(n, _)| *n == tag).ok_or_else(unknown)?;
            if shows(&sections) {
                out.push_str(value);
            }
        }
    }
    if let Some((start, _)) = sections.last() {
        return Err(format!("{{{{{start}}}}} without {{{{/{}}}}}", &start[1..]));
    }
    out.push_str(rest);
    Ok(out)
}

/// The placeholders, for an error: "{{maestro}} or {{id}}".
fn names(values: &[(&str, &str)], flags: &[(&str, bool)]) -> String {
    let values = values.iter().map(|(n, _)| format!("{{{{{n}}}}}"));
    let flags = flags
        .iter()
        .flat_map(|(n, _)| [format!("{{{{#{n}}}}}"), format!("{{{{^{n}}}}}")]);
    let names: Vec<String> = values.chain(flags).collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}
