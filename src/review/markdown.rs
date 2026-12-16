//! Turns the Markdown of a pull request, a task or a comment into HTML, without the HTML of the text
//! itself.

use pulldown_cmark::{
    Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, TextMergeStream, html,
};

use super::escape;

/// Returns `text` as HTML that scena accepts: without an address in a link or an image, because
/// scena refuses a page that names anything outside it. An address shows as text.
pub fn to_html(text: &str) -> String {
    render(text, false)
}

/// Returns `text` as HTML whose web addresses are links that open in a new tab. An image is a link
/// too, so that the page loads nothing from another site.
pub fn to_html_with_links(text: &str) -> String {
    render(text, true)
}

/// What follows the text of a link or an image.
enum LinkEnd {
    /// The end tag of a link.
    Tag,
    /// The address, as text.
    Address(String),
    Nothing,
}

fn render(text: &str, links: bool) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events = Vec::new();
    // The ends of the links and images around the current event.
    let mut ends: Vec<LinkEnd> = Vec::new();
    let mut raw: Option<String> = None;
    let mut code = false;
    for event in TextMergeStream::new(Parser::new_ext(text, options)) {
        match event {
            // HTML has no link inside a link, as an image in a link would be.
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. })
                if links && is_web(&dest_url) && ends.is_empty() =>
            {
                events.push(Event::InlineHtml(link_start(&dest_url).into()));
                ends.push(LinkEnd::Tag);
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                let shown = !matches!(link_type, LinkType::Autolink | LinkType::Email)
                    && !dest_url.starts_with('#');
                ends.push(if shown {
                    LinkEnd::Address(dest_url.into_string())
                } else {
                    LinkEnd::Nothing
                });
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                ends.push(LinkEnd::Address(dest_url.into_string()));
                events.push(Event::Text("image: ".into()));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => match ends.pop() {
                Some(LinkEnd::Tag) => events.push(Event::InlineHtml("</a>".into())),
                Some(LinkEnd::Address(address)) => {
                    events.push(Event::Text(format!(" ({address})").into()));
                }
                Some(LinkEnd::Nothing) | None => {}
            },
            Event::Text(text) if links && !code && ends.is_empty() && raw.is_none() => {
                events.push(Event::InlineHtml(link_addresses(&text).into()));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                code = true;
                events.push(Event::Start(Tag::CodeBlock(kind)));
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                events.push(Event::End(TagEnd::CodeBlock));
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

fn is_web(address: &str) -> bool {
    address.starts_with("https://") || address.starts_with("http://")
}

fn link_start(address: &str) -> String {
    format!(
        "<a href=\"{}\" target=\"_blank\" rel=\"noreferrer\">",
        escape(address)
    )
}

/// Returns `text` as HTML, with a link for each web address in it.
fn link_addresses(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| rest.find(scheme))
        .min()
    {
        let (before, from) = rest.split_at(start);
        let end = from
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`'))
            .unwrap_or(from.len());
        // What ends the sentence is not part of the address.
        let address = from[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\'', '*']);
        out.push_str(&escape(before));
        if matches!(address, "https://" | "http://") {
            out.push_str(address);
        } else {
            out.push_str(&format!("{}{}</a>", link_start(address), escape(address)));
        }
        rest = &from[address.len()..];
    }
    out.push_str(&escape(rest));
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
