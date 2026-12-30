//! A printed hyphen after a syllable connects it to the following one.
/// Repair a broken word using the previous printed boundary. A route
/// break can prevent joining even if a hyphen is present.
pub(crate) fn starts_word(pending_empty: bool, connected: bool) -> bool {
    pending_empty || !connected
}

/// Two copies on one head print a single hyphen if either carries it.
/// These are word boundaries, so a hyphen suppresses both boundaries.
pub(crate) fn merge_breaks(starts: &mut bool, ends: &mut bool, copy: (bool, bool)) {
    *starts &= copy.0;
    *ends &= copy.1;
}

/// A line can be stated independently of the trailing underscore convention.
pub(crate) fn extender(underscored: bool, line: bool) -> Option<bool> {
    (underscored || line).then_some(true)
}

pub(crate) fn strip_extender(raw: &str) -> &str {
    raw.trim_end_matches(|c: char| c == '_' || c.is_whitespace())
}

/// At least one forward reading through both attacks, possibly skipping an ending.
pub(crate) fn goes_on(
    visits: &[mujson_core::Visit],
    from: crate::common::Position,
    to: crate::common::Position,
) -> bool {
    visits.is_empty()
        || visits.iter().enumerate().any(|(index, first)| {
            first.measure == from.bar
                && (first.from..first.to).contains(&from.at)
                && visits[index..]
                    .windows(2)
                    .take_while(|pair| pair[0].measure < pair[1].measure)
                    .map(|pair| pair[1].measure)
                    .chain([from.bar])
                    .any(|bar| bar == to.bar)
        })
}
