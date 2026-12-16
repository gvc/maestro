//! The files of the web app, which `build.rs` puts into the binary.

/// The path of each file, as `/assets/index-Bx3.js`, and its content.
static FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

/// What `/` shows when the binary was built without the web app.
const NOT_BUILT: &str = "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
<title>maestro</title>\n<p>This maestro has no web app in it: <code>make install</code> builds \
both.</p>\n";

/// The page of the app.
const INDEX: &str = "/index.html";

pub(super) struct Asset {
    pub content_type: &'static str,
    pub body: &'static [u8],
    /// The name holds a hash of the content, so the content never changes.
    pub hashed: bool,
}

/// Returns the file that the browser asks for with `path`, or `None` when the app does not have it.
pub(super) fn get(path: &str) -> Option<Asset> {
    let path = if path == "/" { INDEX } else { path };
    let Some((name, body)) = FILES.iter().find(|(name, _)| *name == path) else {
        return (path == INDEX).then_some(Asset {
            content_type: content_type(INDEX),
            body: NOT_BUILT.as_bytes(),
            hashed: false,
        });
    };
    Some(Asset {
        content_type: content_type(name),
        body,
        hashed: name.starts_with("/assets/"),
    })
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}
