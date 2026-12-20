//! Templates: text in which `{{name}}` stands for a value, as in the rules of a plugin and the work
//! rules of `config.yml`.

/// Fills the placeholders of `text`: each `{{name}}` with the value that `values` gives `name`. A
/// name that `values` lacks is an error, and so is a `{{` without its `}}`.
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
        let Some((_, value)) = values.iter().find(|(n, _)| *n == name) else {
            return Err(format!(
                "unknown placeholder {{{{{name}}}}}: use {}",
                choices(values)
            ));
        };
        out.push_str(value);
        rest = &inside[close + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The placeholders of `values`, as "{{maestro}}, {{id}} or {{default}}".
fn choices(values: &[(&str, &str)]) -> String {
    let names: Vec<String> = values
        .iter()
        .map(|(name, _)| format!("{{{{{name}}}}}"))
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => "none".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fills_each_placeholder_once_and_leaves_the_values_as_they_are() {
        let values = [("id", "MAE-3"), ("default", "{{id}} stays")];
        assert_eq!(
            fill("{{id}}: {{default}}, {id} and {x}.", &values).unwrap(),
            "MAE-3: {{id}} stays, {id} and {x}."
        );
        assert_eq!(fill("", &values).unwrap(), "");
    }

    #[test]
    fn an_unknown_or_unclosed_placeholder_is_an_error() {
        let values = [("maestro", "m"), ("id", "i"), ("default", "d")];
        assert_eq!(
            fill("Run {{cli}}.", &values).unwrap_err(),
            "unknown placeholder {{cli}}: use {{maestro}}, {{id}} or {{default}}"
        );
        assert_eq!(
            fill("{{x}}", &values[..2]).unwrap_err(),
            "unknown placeholder {{x}}: use {{maestro}} or {{id}}"
        );
        assert_eq!(
            fill("Run {{maestro.", &values).unwrap_err(),
            "{{ without }}"
        );
    }
}
