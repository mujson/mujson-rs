//! Ink attached to an event, a single head, or the stem of a chord.
use super::*;
use crate::common::playback::HeadLook;
use common::push;

pub(super) fn note_color(node: Xml<'_, '_>) -> Option<String> {
    child(node, "color").and_then(typeface::color)
}

fn size(node: Xml<'_, '_>, grace: bool) -> Option<NotationSize> {
    (value(node, "small") == Some("1")).then_some(if grace {
        NotationSize::GraceCue
    } else {
        NotationSize::Cue
    })
}

pub(super) fn event(reader: &mut Reader<'_, '_>, node: Xml<'_, '_>, head: &mut Head, grace: bool) {
    let color = note_color(node);
    let size = size(node, grace);
    if color.is_some() || size.is_some() {
        push(
            &mut reader.out.appearance.event,
            EventStyle {
                of: marks::name(head, &reader.out.names),
                color,
                size,
            },
        );
    }
    if head.note == "rest" {
        if value(node, "placement").is_some() {
            reader.warn(
                node,
                MUSESCORE_PRINT_LOSS,
                "Kept the rest at its usual height because its position on the staff is unclear",
            );
        }
        dots(reader, node, head);
    }
}

fn dots(reader: &mut Reader<'_, '_>, node: Xml<'_, '_>, head: &mut Head) {
    let placement = match value(node, "dotPosition") {
        Some("up") => Some(Placement::Above),
        Some("down") => Some(Placement::Below),
        _ => None,
    };
    let color = children(node, "NoteDot").find_map(note_color);
    if (placement.is_some() || color.is_some())
        && node
            .ancestors()
            .take(2)
            .any(|n| value(n, "dots").is_some_and(|s| s != "0"))
    {
        push(
            &mut reader.out.appearance.dot,
            DotStyle {
                of: marks::name(head, &reader.out.names),
                placement,
                color,
                size: None,
            },
        );
    }
    if children(node, "NoteDot").any(hidden) {
        reader.warn(
            node,
            IGNORED_HIDDEN_NOTATION,
            "Printed the duration dots together with the note or rest",
        );
    }
}

fn inherit_event(look: &mut HeadLook, chord: Xml<'_, '_>) {
    look.size = look.size.or_else(|| size(chord, false));
    look.color = look.color.take().or_else(|| note_color(chord));
}

pub(super) fn shape(node: Xml<'_, '_>) -> Option<NoteheadShape> {
    match value(node, "head")? {
        "cross" => Some(NoteheadShape::X),
        "xcircle" => Some(NoteheadShape::CircleX),
        "triangle-down" => Some(NoteheadShape::InvertedTriangle),
        "triangle-up" => Some(NoteheadShape::Triangle),
        "slashed1" => Some(NoteheadShape::Slashed),
        "slashed2" => Some(NoteheadShape::BackSlashed),
        raw => raw.parse().ok(),
    }
}

fn look(reader: &mut Reader<'_, '_>, node: Xml<'_, '_>, grace: bool) -> HeadLook {
    let filled = match value(node, "headType") {
        Some("quarter") => Some(true),
        Some("half" | "whole" | "breve") => Some(false),
        _ => None,
    };
    let size = size(node, grace);
    let paren =
        |name| children(node, "Symbol").any(|n| !hidden(n) && value(n, "name") == Some(name));
    let bracketed = (matches!(value(node, "parentheses"), Some("both" | "1"))
        || paren("noteheadParenthesisLeft") && paren("noteheadParenthesisRight"))
    .then(|| "round".into());
    let mut smufl = None;
    let shape = match value(node, "head") {
        Some("altbrevis")
            if node.parent().and_then(|n| value(n, "durationType")) == Some("breve") =>
        {
            smufl = Some("noteheadDoubleWholeSquare".into());
            None
        }
        Some(raw) if raw != "auto" => {
            let shape = shape(node);
            if shape.is_none() {
                reader.warn(
                    node,
                    MUSESCORE_PRINT_LOSS,
                    "Used the usual head for a note with a special shape",
                );
            }
            shape
        }
        _ => None,
    };
    HeadLook {
        color: note_color(node),
        bracketed,
        shape,
        filled,
        size,
        smufl,
    }
}

pub(super) fn head(
    reader: &mut Reader<'_, '_>,
    node: Xml<'_, '_>,
    head: &mut Head,
    grace: bool,
    default_head: Option<NoteheadShape>,
    partner: Option<Xml<'_, '_>>,
) -> Result<()> {
    dots(reader, node, head);
    let mut own = look(reader, node, grace);
    if let Some(partner) = partner {
        let own_chord = node.parent_element().expect("a note in a chord");
        let printed_chord = partner.parent_element().expect("a note in a chord");
        let mut printed = look(reader, partner, false);
        inherit_event(&mut own, own_chord);
        inherit_event(&mut printed, printed_chord);
        own.share(
            rhythm::written(own_chord)?.0,
            printed,
            rhythm::written(printed_chord)?.0,
        );
    }
    let HeadLook {
        color,
        bracketed,
        shape,
        filled,
        size,
        smufl,
    } = own;
    let shape = shape.filter(|look| Some(*look) != default_head);
    if filled.is_some()
        || shape.is_some()
        || bracketed.is_some()
        || smufl.is_some()
        || size.is_some()
        || color.is_some()
    {
        push(
            &mut reader.out.appearance.notehead,
            NoteheadStyle {
                of: marks::name(head, &reader.out.names),
                smufl,
                shape,
                filled,
                bracketed,
                color,
                size,
            },
        );
    }
    Ok(())
}

pub(super) fn stemless(n: Xml<'_, '_>) -> bool {
    matches!(
        value(n, "durationType"),
        Some("whole" | "breve" | "long" | "maxima")
    )
}
pub(super) fn suppressed_stem(n: Xml<'_, '_>) -> bool {
    value(n, "noStem") == Some("1") || child(n, "Stem").is_some_and(hidden)
}
pub(super) fn stem(reader: &mut Reader<'_, '_>, node: Xml<'_, '_>, head: &mut Head, grace: bool) {
    if stemless(node) {
        if value(node, "StemDirection").is_some() {
            reader.warn(
                node,
                MUSESCORE_PRINT_LOSS,
                "Left out the direction on a value without a stem",
            );
        }
        return;
    }

    let stem = child(node, "Stem");
    let direction = if suppressed_stem(node) {
        if grace {
            reader.warn(
                node,
                IGNORED_HIDDEN_NOTATION,
                "Used the usual stem of this grace note",
            );
            None
        } else {
            Some(StemDirection::None)
        }
    } else {
        value(node, "StemDirection").and_then(|s| s.parse().ok())
    };
    let color = stem.and_then(note_color);
    if direction.is_some() || color.is_some() {
        push(
            &mut reader.out.appearance.stem,
            StemStyle {
                of: marks::name(head, &reader.out.names),
                direction,
                color,
                size: None,
            },
        );
    }
}
