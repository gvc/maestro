//! Keeps other websites away from the server. It has no login, and a page of any site can send
//! requests to 127.0.0.1 from the user's browser.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// Passes a request on when it comes from the server's own page, or from a program that is no
/// browser.
pub(super) async fn check(State(port): State<u16>, request: Request, next: Next) -> Response {
    if let Err(why) = allowed(
        request.method(),
        request.uri().path(),
        request.headers(),
        port,
    ) {
        return (StatusCode::FORBIDDEN, why).into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    // No other site shows the page in a frame and gets the user to click in it.
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn allowed(
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    port: u16,
) -> Result<(), &'static str> {
    let text = |name| headers.get(name).map(|v: &HeaderValue| v.as_bytes());
    let own = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    // A site can point its own name at 127.0.0.1. Its requests then count as its own in the browser,
    // but they carry its name.
    let host = text(header::HOST).unwrap_or_default();
    if !own.iter().any(|o| o.as_bytes() == host) {
        return Err("the host is not this server");
    }
    let origin = text(header::ORIGIN);
    if origin.is_some_and(|o| {
        !own.iter()
            .any(|own| format!("http://{own}").as_bytes() == o)
    }) {
        return Err("the request comes from another site");
    }
    // A link of another site may open the page, but nothing under /api.
    let site = text(header::HeaderName::from_static("sec-fetch-site"));
    let elsewhere = site.is_some_and(|s| s != b"same-origin" && s != b"none");
    if elsewhere && (path.starts_with("/api/") || method != Method::GET) {
        return Err("the request comes from another site");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(method: Method, path: &str, headers: &[(&'static str, &str)]) -> bool {
        let headers = headers
            .iter()
            .map(|(name, value)| {
                (
                    header::HeaderName::from_static(name),
                    HeaderValue::from_str(value).unwrap(),
                )
            })
            .collect();
        allowed(&method, path, &headers, 4127).is_ok()
    }

    #[test]
    fn the_own_page_and_other_programs_pass() {
        let host = ("host", "127.0.0.1:4127");
        assert!(check(Method::GET, "/", &[host]));
        assert!(check(Method::POST, "/api/tasks", &[host]));
        let own = [
            ("host", "localhost:4127"),
            ("origin", "http://localhost:4127"),
            ("sec-fetch-site", "same-origin"),
        ];
        assert!(check(Method::POST, "/api/tasks", &own));
    }

    #[test]
    fn a_name_that_points_here_does_not_pass() {
        for host in ["evil.example:4127", "127.0.0.1:80", "127.0.0.1", ""] {
            assert!(
                !check(Method::GET, "/api/events", &[("host", host)]),
                "{host}"
            );
        }
        assert!(!check(Method::GET, "/", &[]));
    }

    #[test]
    fn another_site_may_only_link_to_the_page() {
        let host = ("host", "127.0.0.1:4127");
        let cross = ("sec-fetch-site", "cross-site");
        assert!(check(Method::GET, "/", &[host, cross]));
        assert!(!check(Method::GET, "/api/events", &[host, cross]));
        assert!(!check(Method::POST, "/", &[host, cross]));
        // Another port of this computer is another origin, on the same site.
        let near = ("sec-fetch-site", "same-site");
        assert!(!check(Method::POST, "/api/tasks", &[host, near]));
        for origin in ["https://evil.example", "http://localhost:3000", "null"] {
            let origin = ("origin", origin);
            assert!(!check(Method::POST, "/api/tasks", &[host, origin]));
        }
    }
}
