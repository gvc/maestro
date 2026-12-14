//! The project filter's match.

use crate::store::Project;

/// The indexes of the projects whose prefix or name matches `query`, best match first. An empty
/// query matches every project, in config order.
///
/// Matching ignores case and spaces in the query. From best to worst: the whole prefix or name,
/// its start, a run of letters inside it, then its letters in order with gaps, fewer gaps first.
/// Ties keep config order.
pub(crate) fn match_projects(query: &str, projects: &[Project]) -> Vec<usize> {
    let q = query.split_whitespace().collect::<String>().to_lowercase();
    if q.is_empty() {
        return (0..projects.len()).collect();
    }
    let mut matches: Vec<(Score, usize)> = projects
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let prefix = score(&q, &p.prefix.to_lowercase());
            let name = score(&q, &p.name.to_lowercase());
            let best = prefix.into_iter().chain(name).min()?;
            Some((best, i))
        })
        .collect();
    matches.sort_by_key(|(score, _)| *score);
    matches.into_iter().map(|(_, i)| i).collect()
}

/// Ranks one match: lower tiers are better, and inside a tier lower costs are.
type Score = (u8, usize);

/// Matches lower-case `q` against lower-case `s`.
fn score(q: &str, s: &str) -> Option<Score> {
    if q == s {
        return Some((0, 0));
    }
    if s.starts_with(q) {
        return Some((1, s.len() - q.len())); // shorter names first
    }
    if let Some(at) = s.find(q) {
        return Some((2, at)); // earlier runs first
    }
    subsequence_gaps(q, s).map(|gaps| (3, gaps))
}

/// Whether the characters of `q`, which is not empty, appear in `s` in order, and the fewest
/// characters of `s` between them in any such match.
pub(crate) fn subsequence_gaps(q: &str, s: &str) -> Option<usize> {
    let q: Vec<char> = q.chars().collect();
    let s: Vec<char> = s.chars().collect();
    let mut best: Option<usize> = None;
    for start in 0..s.len() {
        if s[start] != q[0] {
            continue;
        }
        let (mut j, mut end) = (1, start);
        for (k, c) in s.iter().enumerate().skip(start + 1) {
            if j < q.len() && *c == q[j] {
                (j, end) = (j + 1, k);
            }
        }
        if j < q.len() {
            break; // later starts match no more
        }
        let gaps = end - start + 1 - q.len();
        best = Some(best.map_or(gaps, |b| b.min(gaps)));
    }
    best
}
