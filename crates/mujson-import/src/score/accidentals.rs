//! A written MusicXML accidental requests ink. Core decides whether the sign is already required.
use super::*;
use mujson_core::Read;

#[derive(Clone, Copy)]
pub(super) enum Layer {
    Main,
    Grace(usize),
    Tail(usize),
}

struct Claim {
    unit: usize,
    layer: Layer,
    head: usize,
    ordinal: usize,
    location: (usize, usize),
    hidden: bool,
    bracketed: Option<String>,
    editorial: bool,
    with_natural: bool,
    smufl: Option<String>,
    color: Option<String>,
    size: Option<NotationSize>,
}

struct Lane {
    part: String,
    claims: Vec<Claim>,
}

// Claims use the order of emitted units, excluding tuplets and spaces. This also
// addresses anonymous or duplicate-pitch heads without adding any score IDs.
#[derive(Default)]
pub(crate) struct Claims(BTreeMap<(usize, String), Lane>);

impl Claims {
    pub(super) fn observe(
        &mut self,
        site: (usize, &str, usize),
        part: &PartReader<'_, '_, '_>,
        layer: Layer,
        heads: &[rhythm::SourceHead<'_, '_>],
    ) -> Result<()> {
        let (bar, voice, unit) = site;
        for (index, head) in heads.iter().enumerate() {
            // One of an unpitched note is left out, with a notice (notation::head). A tablature
            // prints none.
            let printed =
                child(head.xml, "unpitched").is_none() && !part.tablatures.has(head.staff);
            let Some(node) = child(head.xml, "accidental").filter(|_| printed) else {
                continue;
            };
            let flag = |name| match node.attribute(name) {
                None | Some("no") => Ok(false),
                Some("yes") => Ok(true),
                _ => Err(at(
                    node,
                    INVALID_MUSICXML_ACCIDENTAL,
                    "Accidental attributes cautionary/parentheses/bracket/editorial require yes \
                     or no",
                )),
            };
            flag("cautionary")?;
            let editorial = flag("editorial")?;
            let bracketed = match (flag("parentheses")?, flag("bracket")?) {
                (true, true) => {
                    return Err(at(
                        node,
                        INVALID_MUSICXML_BRACKETS,
                        "Choose brackets or parentheses for this accidental, not both",
                    ));
                }
                (true, false) => Some("round".into()),
                (_, true) => Some("square".into()),
                _ => editorial.then(|| "square".into()),
            };
            let glyph = node
                .attribute("smufl")
                .or_else(|| match node.text().map(str::trim) {
                    Some("natural-flat") => Some("accidentalNaturalFlat"),
                    Some("natural-sharp") => Some("accidentalNaturalSharp"),
                    Some("sharp-sharp") => Some("accidentalSharpSharp"),
                    _ => None,
                });
            let with_natural = matches!(
                glyph,
                Some("accidentalNaturalFlat" | "accidentalNaturalSharp")
            );
            let smufl = glyph.filter(|_| !with_natural).map(str::to_owned);
            let size = match node.attribute("size") {
                None => None,
                Some("grace-cue") => Some(NotationSize::GraceCue),
                Some(raw @ ("full" | "cue" | "large")) => raw.parse().ok(),
                Some(_) => {
                    return Err(at(
                        node,
                        INVALID_MUSICXML_APPEARANCE,
                        "Check the size of this accidental",
                    ));
                }
            };
            self.0
                .entry((bar, voice.into()))
                .or_insert_with(|| Lane {
                    part: part.id.clone(),
                    claims: Vec::new(),
                })
                .claims
                .push(Claim {
                    unit,
                    layer,
                    head: index,
                    ordinal: head.name.ordinal,
                    location: xml::location(node),
                    hidden: xml::hidden(node),
                    bracketed,
                    editorial,
                    with_natural,
                    smufl,
                    color: node.attribute("color").map(str::to_owned),
                    size,
                });
        }
        Ok(())
    }

    pub(crate) fn apply(
        self,
        read: Read,
        source: &names::SourceNames<'_>,
        notices: &mut Vec<Diagnostic>,
        origins: &mut source::Origins,
        root: Xml<'_, '_>,
    ) -> Result<Read> {
        if self.0.is_empty() {
            return Ok(read);
        }
        let necessities = mujson_core::interop::accidental_requirements(&read.score);
        let mut decorate = Vec::new();
        for ((bar, voice), lane) in self.0 {
            let Some(units) = mujson_core::interop::voice_heads(&read.score, bar, &voice) else {
                continue;
            };
            let mut edits = Vec::new();
            for claim in lane.claims {
                let head = units.get(claim.unit).and_then(|item| match claim.layer {
                    Layer::Main => item.main.get(claim.head),
                    Layer::Grace(i) => item.before.get(i)?.get(claim.head),
                    Layer::Tail(i) => item.after.get(i)?.get(claim.head),
                });
                let required = head
                    .and_then(|head| necessities.get(head))
                    .copied()
                    .ok_or_else(|| {
                        xml::failure(
                            NOTATION_ACCIDENTAL_CONTEXT_UNAVAILABLE,
                            Some(claim.location),
                            "It is unclear whether this note needs its accidental. Check the key \
                             and the previous notes on this staff",
                        )
                    })?;
                if claim.hidden {
                    if required {
                        return Err(xml::failure(
                            NOTATION_ACCIDENTAL_HIDE_REQUIRED,
                            Some(claim.location),
                            "This accidental is needed to read the pitch. Make it visible",
                        ));
                    }
                    notices.push(
                        Diagnostic::new(
                            IGNORED_HIDDEN_ACCIDENTAL,
                            mujson_core::Severity::Info,
                            "",
                            "Left out a hidden accidental that was unnecessary",
                        )
                        .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
                        .with_location(claim.location),
                    );
                } else if !required
                    || claim.bracketed.is_some()
                    || claim.editorial
                    || claim.with_natural
                    || claim.smufl.is_some()
                    || claim.color.is_some()
                    || claim.size.is_some()
                {
                    edits.push((claim, !required));
                }
            }
            if !edits.is_empty() {
                decorate.push((bar, voice, lane.part, edits));
            }
        }
        if decorate.is_empty() {
            return Ok(read);
        }
        let mut document = read.score.into_document();
        let styles = document
            .appearance
            .get_or_insert_with(Appearance::default)
            .accidental
            .get_or_insert_with(Vec::new);
        for (bar, voice, part, edits) in decorate {
            let items = document.music.measures[bar]
                .voices
                .as_mut()
                .expect("checked voices")
                .0
                .iter_mut()
                .find(|(name, _)| *name == voice)
                .expect("indexed voice");
            let mut measured = Vec::new();
            measured_items(&mut items.1, &mut measured);
            for (claim, courtesy) in edits {
                let id = name_slot(measured[claim.unit], claim.layer, claim.head);
                let of = id
                    .get_or_insert_with(|| {
                        names::HeadName {
                            source: None,
                            ordinal: claim.ordinal,
                            grace: !matches!(claim.layer, Layer::Main),
                        }
                        .resolve(&part, source)
                    })
                    .clone();
                origins.style("accidental", styles.len(), claim.location);
                styles.push(AccidentalStyle {
                    of,
                    courtesy: courtesy.then_some(true),
                    bracketed: claim.bracketed,
                    position: claim.editorial.then(|| "above".into()),
                    with_natural: claim.with_natural.then_some(true),
                    smufl: claim.smufl,
                    color: claim.color,
                    size: claim.size,
                });
            }
        }
        origins.check(document, root)
    }
}

fn measured_items<'a>(items: &'a mut [Item], output: &mut Vec<&'a mut Item>) {
    for item in items {
        match item {
            Item::Tuplet(tuplet) => measured_items(&mut tuplet.items, output),
            Item::Space(_) => {}
            _ => output.push(item),
        }
    }
}

fn name_slot(item: &mut Item, layer: Layer, head: usize) -> &mut Option<String> {
    let (main, before, after) = match item {
        Item::Note(note) => (&mut note.id, &mut note.graces, &mut note.tail_graces),
        Item::Chord(chord) => (
            &mut chord.chord[head].id,
            &mut chord.graces,
            &mut chord.tail_graces,
        ),
        _ => unreachable!("measured unit"),
    };
    let grace = match layer {
        Layer::Main => return main,
        Layer::Grace(i) => &mut before.as_mut().expect("indexed graces")[i],
        Layer::Tail(i) => &mut after.as_mut().expect("indexed tail graces")[i],
    };
    match grace {
        Grace::Note(row) => &mut row.id,
        Grace::Chord(row) => &mut row.chord[head].id,
    }
}
