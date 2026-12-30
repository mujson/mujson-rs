//! Keep a side specified on the sign. Write an inherited side only
//! where the checked document would put the sign on the other side.
use super::*;

pub(super) struct Side {
    placement: Placement,
    explicit: bool,
    span: bool,
}

pub(super) fn stated(host: Xml<'_, '_>) -> Option<Placement> {
    lines::side(value(host, "placement")).or_else(|| lines::side(value(host, "direction")))
}

impl Side {
    pub(super) fn for_object(
        host: Xml<'_, '_>,
        fallback: Option<Placement>,
        span: bool,
    ) -> Option<Self> {
        let stated = stated(host);
        Some(Self {
            placement: stated.or(fallback)?,
            explicit: stated.is_some(),
            span,
        })
    }
}

impl Reader<'_, '_> {
    // In polyphony, current-voice signs follow voices 1/3 above and 2/4 below.
    // For a staff-wide sign MuseScore uses the instrument family, even
    // when an instrumental staff has lyrics or the vocal staff has none.
    pub(super) fn print_side(&mut self, n: Xml<'_, '_>, id: &str, staff: usize, span: bool) {
        let host = if n.has_tag_name("endText") {
            n.parent_element().unwrap_or(n)
        } else {
            n
        };
        let tag = host.tag_name().name();
        let mut side = self.face(host).side;
        if matches!(
            (tag, value(host, "style")),
            ("StaffText", Some("dynamics")) | ("RehearsalMark", Some("expression"))
        ) {
            // Borrowing the font of another palette leaves the sign on
            // its own staff or system anchor.
            side = self.input.sheet.kind_side(host);
        }
        if matches!(tag, "Expression" | "Dynamic" | "HairPin") {
            let solo = value(host, "voiceAssignment") == Some("currentVoiceOnly");
            let index = solo.then(|| voice_index(host)).flatten();
            if let Some(v) = index {
                side = Some(if v % 2 == 0 {
                    Placement::Above
                } else {
                    Placement::Below
                });
            } else if let Some(vocal) = self.input.staffs[staff].vocal {
                side = Some(if vocal {
                    Placement::Above
                } else {
                    Placement::Below
                });
            }
        }
        // A crescendo's words can produce a separate point dynamic.
        // Its placement belongs to a direction even when it shares the line's XML.
        if let Some(claim) = Side::for_object(host, side, span) {
            self.pending.sides.insert(id.to_owned(), claim);
        }
    }

    pub(super) fn placements(
        &mut self,
        score: &mujson_core::Score,
    ) -> BTreeMap<String, (Placement, bool)> {
        // A point can disappear when signs are merged. Only retain live names.
        let mut sides = BTreeMap::new();
        for guess in score.derive(mujson_core::DerivationRule::DirectionPlacement) {
            let Some(name) = guess.address.name else {
                continue;
            };
            let Some(Side {
                placement: side,
                span,
                explicit,
            }) = self.pending.sides.remove(&name)
            else {
                continue;
            };
            if explicit
                || matches!(
                    (side, guess.value.as_str()),
                    (Placement::Above, Some("below")) | (Placement::Below, Some("above"))
                )
            {
                sides.insert(name, (side, span));
            }
        }
        sides
    }
}

pub(super) fn record(look: &mut Appearance, mut sides: BTreeMap<String, (Placement, bool)>) {
    for row in look.direction.iter_mut().flatten() {
        row.placement = sides.remove(&row.of).map(|p| p.0);
    }
    for pedal in look.pedal.iter_mut().flatten() {
        pedal.placement = sides.remove(&pedal.of).map(|p| p.0);
    }
    for row in look.span.iter_mut().flatten() {
        if let Some((place, _)) = sides.remove(&row.of) {
            row.placement = Some(place);
        }
    }
    for (of, (side, span)) in sides {
        if span {
            let mut span = SpanStyle::new(of);
            span.placement = Some(side);
            push(&mut look.span, span);
        } else {
            push(
                &mut look.direction,
                DirectionStyle {
                    of,
                    placement: Some(side),
                    ..Default::default()
                },
            );
        }
    }
}

/// A current-voice sign belongs to a written slot even during its rests.
/// A beam additionally needs a second chord sounding during its own span
/// (beams::Activity). Keep the original slot number for both conventions.
pub(super) fn voice_index(host: Xml<'_, '_>) -> Option<usize> {
    let voice = host.ancestors().find(|r| r.has_tag_name("voice"))?;
    let mut voices = children(voice.parent_element()?, "voice").enumerate();
    let first = voices.next()?;
    let second = voices.next()?;
    [first, second]
        .into_iter()
        .chain(voices)
        .find_map(|(i, v)| (v == voice).then_some(i))
}
