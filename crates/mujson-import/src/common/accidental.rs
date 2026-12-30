//! A printed accidental is a reminder exactly when ordinary reading
//! would omit it. Only a source claim can request or suppress this ink.
use crate::{codes::*, xml};
use mujson_core::Diagnostic;

// Hidden signs carry no courtesy, shape or bracket request.
pub(crate) fn printed(
    required: Option<bool>,
    hidden: bool,
    location: (usize, usize),

    notices: &mut Vec<Diagnostic>,
) -> xml::Result<Option<bool>> {
    let Some(required) = required else {
        return Err(xml::failure(
            NOTATION_ACCIDENTAL_CONTEXT_UNAVAILABLE,
            Some(location),
            "It is unclear whether this note needs its accidental. Check the key and the previous notes on this staff",
        ));
    };
    if hidden {
        let (code, message) = if required {
            (RESTORED_REQUIRED_ACCIDENTAL,"The source hides this accidental. It will be printed because it is needed to read the pitch")
        } else {
            (
                IGNORED_HIDDEN_ACCIDENTAL,
                "Left out a hidden accidental that was unnecessary",
            )
        };
        notices.push(
            Diagnostic::new(code, mujson_core::Severity::Info, "", message).with_location(location),
        );
        return Ok(None);
    }
    Ok(Some(!required))
}
