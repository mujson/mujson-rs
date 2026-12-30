//! Rules about noteheads that do not depend on the kind of source.
use crate::{xml, Diagnostic, ImportError, SOURCE_REPAIRED};

pub(crate) fn same<T: PartialEq, P: PartialEq>(
    first: (&T, &P, Option<u32>),
    second: (&T, &P, Option<u32>),
) -> bool {
    first.0 == second.0
        && first.1 == second.1
        && !first.2.zip(second.2).is_some_and(|(a, b)| a != b)
}

/// A unison with two sets of signs needs two printed voices. The reader
/// supplies the details to compare and takes care of references to the survivor.
pub(crate) fn duplicate(
    site: (usize, usize),
    identical: bool,
    code: &'static str,
    conflict: impl FnOnce() -> String,
) -> Result<Diagnostic, ImportError> {
    if !identical {
        return Err(xml::failure(code, Some(site), conflict()));
    }
    Ok(Diagnostic::new(
        SOURCE_REPAIRED,
        mujson_core::Severity::Info,
        "",
        "The chord has the same notehead twice. Kept one copy",
    )
    .with_location(site))
}

/// The main note of a grace group whose own main note is not printed, found by the slur from the
/// group: the only printed note where the slur ends.
pub(crate) fn grace_host<T>(mut printed_there: impl Iterator<Item = T>) -> Option<T> {
    let first = printed_there.next()?;
    printed_there.next().is_none().then_some(first)
}

pub(crate) const GRACE_ACROSS_BAR: &str =
    "Used the slur across the barline to tell which note the grace notes belong to";
