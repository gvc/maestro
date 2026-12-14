//! Lexical path functions as Go's `path/filepath` has them on Unix.
//!
//! Paths here are text: maestro reads them from the environment and from `config.yml`, and prints
//! them in messages, so the Go text and the Rust text must agree.

/// Returns the shortest path that names the same file as `path`, by lexical processing only, as
/// Go's `filepath.Clean`: repeated slashes become one, `.` elements go, each `..` removes the
/// element before it, and a `..` right after the root goes. An empty result is `.`.
pub fn clean(path: &str) -> String {
    let rooted = path.starts_with('/');
    let mut elems: Vec<&str> = Vec::new();
    for elem in path.split('/') {
        match elem {
            "" | "." => {}
            ".." => {
                if elems.last().is_some_and(|last| *last != "..") {
                    elems.pop();
                } else if !rooted {
                    elems.push("..");
                }
            }
            _ => elems.push(elem),
        }
    }
    let joined = elems.join("/");
    match (rooted, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_owned(),
        (false, false) => joined,
    }
}

/// Joins the non-empty elements with `/` and cleans the result, as Go's `filepath.Join`. With no
/// non-empty element it returns an empty string.
pub fn join(elems: &[&str]) -> String {
    let parts: Vec<&str> = elems.iter().copied().filter(|e| !e.is_empty()).collect();
    if parts.is_empty() {
        return String::new();
    }
    clean(&parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_matches_go() {
        for (path, want) in [
            ("", "."),
            ("/", "/"),
            ("/tmp/mh/", "/tmp/mh"),
            ("a//b/./c/", "a/b/c"),
            ("/a/b/../c", "/a/c"),
            ("/../a", "/a"),
            ("a/../..", ".."),
            ("../a/..", ".."),
            ("./", "."),
        ] {
            assert_eq!(clean(path), want, "clean({path:?})");
        }
    }

    #[test]
    fn join_matches_go() {
        assert_eq!(join(&["/Users/u", ".maestro"]), "/Users/u/.maestro");
        assert_eq!(join(&["/Users/u", ""]), "/Users/u");
        assert_eq!(join(&["", "code"]), "code");
        assert_eq!(join(&["", ""]), "");
    }
}
