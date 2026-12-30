//! A staff step and a printed instrument, after resolving its identity in the source.
use super::{names::SourceNames, Instrument, NoteheadShape};
use mujson_core::schema::STAFF_POSITIONS;

/// A position on the staff, where the format has it.
pub(crate) fn position(steps: i32) -> Option<i8> {
    let (low, high) = STAFF_POSITIONS;
    (low..=high)
        .contains(&i64::from(steps))
        .then_some(steps as i8)
}

pub(crate) fn instrument(
    names: &SourceNames<'_>,
    name: Option<&str>,
    position: i8,
    shape: NoteheadShape,
) -> Instrument {
    let name = name.map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "));
    let name = name.filter(|name| !name.is_empty());
    Instrument {
        id: names.fresh(&identifier(name.as_deref().unwrap_or_default())),
        name,
        position,
        notehead: (shape != NoteheadShape::Normal).then_some(shape),
    }
}

/// `Closed Hi-Hat` is `closed_hi_hat`. In small letters no name has the form of a pitch.
fn identifier(name: &str) -> String {
    let words = name.split(|letter: char| !letter.is_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return "instrument".into();
    }
    words.join("_").to_lowercase()
}
