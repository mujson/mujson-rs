//! Explicit accidentals are claims about ink. Determine necessity after
//! validating the complete set of simultaneous voices, keys and ties.
use super::*;

pub(super) fn observe<'a, 'i>(reader: &mut Reader<'a, 'i>, n: Xml<'a, 'i>, h: &mut Head) {
    let bracket = match value(n, "bracket") {
        Some("1") => Some("round"),
        Some("2") => Some("square"),
        _ => None,
    };
    let natural = matches!(
        value(n, "subtype"),
        Some("accidentalNaturalSharp" | "accidentalNaturalFlat")
    );
    let mut row = AccidentalStyle::new(marks::name(h, &reader.out.names));
    row.bracketed = bracket.map(String::from);
    row.with_natural = natural.then_some(true);
    row.color = notes::note_color(n);
    row.position = lines::side(value(n, "placement")).map(|side| side.as_str().to_owned());
    row.size = (value(n, "small") == Some("1")).then_some(NotationSize::Cue);
    reader.pending.accidentals.insert(row.of.clone(), (row, n));
}

impl Reader<'_, '_> {
    pub(super) fn decorate(
        &mut self,
        read: mujson_core::Read,
        root: Xml<'_, '_>,
    ) -> Result<mujson_core::Read> {
        if self.pending.accidentals.is_empty() && self.pending.sides.is_empty() {
            return Ok(read);
        }
        let need = mujson_core::interop::accidental_requirements(&read.score);
        let mut edits = vec![];
        for (bar, m) in read.score.document().music.measures.iter().enumerate() {
            let Some(voices) = &m.voices else { continue };
            for (voice, items) in &voices.0 {
                let Some(units) = mujson_core::interop::voice_heads(&read.score, bar, voice) else {
                    continue;
                };
                let mut heads = vec![];
                notes(items, &mut heads);
                let sites = units.iter().flat_map(|u| {
                    u.before
                        .iter()
                        .flatten()
                        .chain(&u.main)
                        .chain(u.after.iter().flatten())
                });
                for (id, site) in heads.into_iter().zip(sites) {
                    let Some(id) = id else { continue };
                    if let Some((row, node)) = self.pending.accidentals.get_mut(id) {
                        let Some(courtesy) = crate::common::accidental::printed(
                            need.get(site).copied(),
                            hidden(*node),
                            xml::location(*node),
                            &mut self.out.notices,
                        )?
                        else {
                            continue;
                        };
                        row.courtesy = courtesy.then_some(true);
                        if courtesy
                            || row.bracketed.is_some()
                            || row.with_natural.is_some()
                            || row.color.is_some()
                            || row.size.is_some()
                            || row.position.is_some()
                        {
                            edits.push(row.clone());
                        }
                    }
                }
            }
        }
        let sides = self.placements(&read.score);
        if edits.is_empty() && sides.is_empty() {
            return Ok(read);
        }
        let mut doc = read.score.into_document();
        let look = doc.appearance.get_or_insert_with(Appearance::default);
        if !edits.is_empty() {
            look.accidental = Some(edits);
        }
        placement::record(look, sides);
        self.out.origins.check(doc, root)
    }
}

fn notes<'a>(items: &'a [Item], rows: &mut Vec<Option<&'a str>>) {
    for item in items {
        let (before, after) = match item {
            Item::Note(n) => (&n.graces, &n.tail_graces),
            Item::Chord(c) => (&c.graces, &c.tail_graces),
            Item::Tuplet(t) => {
                notes(&t.items, rows);
                continue;
            }
            _ => continue,
        };
        group(before, rows);
        match item {
            Item::Note(n) => rows.push(n.id.as_deref()),
            Item::Chord(c) => rows.extend(c.chord.iter().map(|h| h.id.as_deref())),
            _ => unreachable!(),
        }
        group(after, rows);
    }
}

fn group<'a>(items: &'a Option<Vec<Grace>>, rows: &mut Vec<Option<&'a str>>) {
    for item in items.iter().flatten() {
        match item {
            Grace::Note(n) => rows.push(n.id.as_deref()),
            Grace::Chord(c) => rows.extend(c.chord.iter().map(|h| h.id.as_deref())),
        }
    }
}
