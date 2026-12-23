//! Text with `{{name}}` placeholders: the prompts and the rules of the plugins.

/// Fills the placeholders of `text` from `values`, pairs of a name and its value. Any other
/// placeholder is an error, and so is a `{{` without its `}}`. A value is not filled again, so it
/// may hold `{{`.
pub(crate) fn fill(text: &str, values: &[(&str, &str)]) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let inside = &rest[open + 2..];
        let Some(close) = inside.find("}}") else {
            return Err("{{ without }}".into());
        };
        let name = &inside[..close];
        let Some((_, value)) = values.iter().find(|(known, _)| *known == name) else {
            let known: Vec<String> = values.iter().map(|(n, _)| format!("{{{{{n}}}}}")).collect();
            return Err(format!(
                "unknown placeholder {{{{{name}}}}}: use {}",
                known.join(" or ")
            ));
        };
        out.push_str(value);
        rest = &inside[close + 2..];
    }
    out.push_str(rest);
    Ok(out)
}
