//! Turns the Markdown of a pull request or a comment into HTML that scena accepts: no HTML of the
//! text itself, and no address in a link or an image, because scena refuses a page that names
//! anything outside it. An address shows as text.

use pulldown_cmark::{Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html};

/// Returns `text` as HTML.
pub fn to_html(text: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events = Vec::new();
    // The addresses of the links and images around the current event. `None` shows none.
    let mut addresses: Vec<Option<String>> = Vec::new();
    let mut raw: Option<String> = None;
    for event in Parser::new_ext(text, options) {
        match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let shown = !matches!(link_type, LinkType::Autolink | LinkType::Email)
                    && !dest_url.starts_with('#');
                addresses.push(shown.then(|| dest_url.into_string()));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                addresses.push(Some(dest_url.into_string()));
                events.push(Event::Text("image: ".into()));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some(Some(address)) = addresses.pop() {
                    events.push(Event::Text(format!(" ({address})").into()));
                }
            }
            Event::Start(Tag::HtmlBlock) => raw = Some(String::new()),
            Event::End(TagEnd::HtmlBlock) => {
                let text = without_tags(&raw.take().unwrap_or_default());
                if !text.trim().is_empty() {
                    events.push(Event::Start(Tag::Paragraph));
                    events.push(Event::Text(text.into()));
                    events.push(Event::End(TagEnd::Paragraph));
                }
            }
            Event::Html(html) => {
                if let Some(raw) = &mut raw {
                    raw.push_str(&html);
                }
            }
            // The text between two inline tags is an event of its own.
            Event::InlineHtml(html) if html.starts_with("<br") => events.push(Event::HardBreak),
            Event::InlineHtml(html) => {
                let text = without_tags(&html);
                if !text.is_empty() {
                    events.push(Event::Text(text.into()));
                }
            }
            // The page has its own first two levels.
            Event::Start(Tag::Heading { level, .. }) => events.push(Event::Start(Tag::Heading {
                level: lower(level),
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
            })),
            Event::End(TagEnd::Heading(level)) => {
                events.push(Event::End(TagEnd::Heading(lower(level))));
            }
            event => events.push(event),
        }
    }
    let mut out = String::new();
    html::push_html(&mut out, events.into_iter());
    out
}

fn lower(level: HeadingLevel) -> HeadingLevel {
    match level {
        HeadingLevel::H1 => HeadingLevel::H3,
        HeadingLevel::H2 => HeadingLevel::H4,
        HeadingLevel::H3 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

/// The HTML tags that people write in Markdown.
const TAGS: [&str; 40] = [
    "a",
    "b",
    "blockquote",
    "br",
    "center",
    "code",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "ol",
    "p",
    "picture",
    "pre",
    "source",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];

/// Returns `html` without its comments and its [`TAGS`]. Any other tag is a placeholder, as in
/// `maestro check <ID> <N>`, and stays.
fn without_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let (end, drop) = if rest.starts_with("<!--") {
            ("-->", true)
        } else {
            (">", is_tag(rest))
        };
        let len = rest.find(end).map_or(rest.len(), |i| i + end.len());
        if !drop {
            out.push_str(&rest[..len]);
        }
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// Reports whether `html` starts with one of [`TAGS`], opening or closing.
fn is_tag(html: &str) -> bool {
    let name = html.trim_start_matches(['<', '/']);
    let end = name
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(name.len());
    // In capitals it is a placeholder, as `<A>`: HTML in Markdown is written in lower case.
    TAGS.contains(&&name[..end])
}
