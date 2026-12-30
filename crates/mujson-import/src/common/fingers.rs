//! Printed finger numbers and changes of finger in either source.
pub(crate) fn entries(raw: &str) -> Option<Vec<(&str, bool)>> {
    let entries = raw
        .split_whitespace()
        .map(|token| {
            token
                .strip_prefix('(')
                .and_then(|token| token.strip_suffix(')'))
                .map_or((token, false), |token| (token, true))
        })
        .collect::<Vec<_>>();
    if entries.is_empty()
        || !entries.iter().all(|(token, _)| {
            token
                .split('-')
                .all(|digit| matches!(digit, "0" | "1" | "2" | "3" | "4" | "5"))
        })
    {
        return None;
    }
    Some(entries)
}
