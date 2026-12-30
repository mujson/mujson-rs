use super::*;
use rhythm::SourceHead;

const INVALID: &str = INVALID_MUSICXML_BEAM;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mark {
    Start,
    Join,
    End,
    HookLeft,
    HookRight,
}

struct BeamMarks<'a, 'i> {
    levels: [Option<Mark>; 8],
    element: Option<Xml<'a, 'i>>,
}

impl<'a, 'i> BeamMarks<'a, 'i> {
    fn read(note: Xml<'a, 'i>, written: usize, out: &mut Output) -> Result<Self> {
        let mut levels = [None; 8];
        let mut element = None;
        let mut duplicate = None;
        for row in children(note, "beam") {
            let beam = row
                .attribute("number")
                .unwrap_or("1")
                .parse::<usize>()
                .ok()
                .filter(|&level| (1..=8).contains(&level))
                .ok_or_else(|| at(row, INVALID, "Give this beam a number from 1 to 8"))?;
            let mark = match row.text().map(str::trim) {
                Some("begin") => Mark::Start,
                Some("continue") => Mark::Join,
                Some("end") => Mark::End,
                Some("forward hook") => Mark::HookRight,
                Some("backward hook") => Mark::HookLeft,
                _ => return Err(at(
                    row,
                    INVALID,
                    "Check the beam marking on this note. Say where the beam begins, continues or \
                 ends, or mark a hook",
                )),
            };
            read_fan(row, out)?;
            if let Some(earlier) = levels[beam - 1].replace(mark) {
                if earlier != mark || duplicate.replace((row, mark)).is_some() {
                    return Err(at(
                        row,
                        INVALID,
                        "This note has two beams with the same number and their levels are unclear",
                    ));
                }
            }
            element.get_or_insert(row);
        }
        if let Some((source, mark)) = duplicate {
            let mut missing = levels[..written.min(8)]
                .iter_mut()
                .enumerate()
                .filter(|(_, row)| row.is_none());
            let (index, level) = missing
                .next()
                .filter(|_| missing.next().is_none())
                .ok_or_else(|| {
                    at(
                        source,
                        INVALID,
                        "This beam number is repeated and it is unclear which level is missing",
                    )
                })?;
            let neighbor = |other: Xml<'a, 'i>| {
                children(other, "beam")
                    .find(|row| {
                        row.attribute("number").unwrap_or("1").parse::<usize>() == Ok(index + 1)
                    })
                    .and_then(|row| row.text())
                    .map(str::trim)
            };
            let voice = |other| value(other, "voice").unwrap_or("1");
            let same_voice =
                |other: &Xml<'a, 'i>| other.has_tag_name("note") && voice(*other) == voice(note);
            let previous = note
                .prev_siblings()
                .skip(1)
                .find(same_voice)
                .and_then(neighbor);
            let next = note
                .next_siblings()
                .skip(1)
                .find(same_voice)
                .and_then(neighbor);
            let entering = matches!(previous, Some("begin" | "continue"));
            let leaving = matches!(next, Some("continue" | "end"));
            if !matches!(
                (mark, entering, leaving),
                (Mark::Start, false, true) | (Mark::Join, true, true) | (Mark::End, true, false)
            ) {
                return Err(at(
                    source,
                    INVALID,
                    "The notes on either side do not tell which beam is missing",
                ));
            }
            *level = Some(mark);
            out.notices.push(xml::notice(
                source,
                SOURCE_REPAIRED,
                "One beam number occurs twice. Used the second copy for the missing level \
                 indicated by the adjacent notes",
            ));
        }
        Ok(Self { levels, element })
    }

    fn merge(&mut self, other: Self) -> Result<()> {
        for (old, new) in self.levels.iter_mut().zip(other.levels) {
            if let Some(new) = new {
                if old.replace(new).is_some_and(|previous| previous != new) {
                    return Err(at(
                        other.element.expect("beam mark"),
                        INVALID,
                        "The notes in this chord disagree about this beam level. Give all notes \
                         the same beam here",
                    ));
                }
            }
        }
        self.element = self.element.or(other.element);
        Ok(())
    }
}

pub(super) fn read_fan(row: Xml<'_, '_>, out: &mut Output) -> Result<()> {
    match row.attribute("fan") {
        None | Some("none") => {}
        Some("accel" | "rit") => out.notices.push(xml::notice(
            row,
            MUSICXML_FEATHERED_BEAM_LOSS,
            "Read this feathered beam as an ordinary beam. The notes keep their written \
             lengths",
        )),
        _ => {
            return Err(at(
                row,
                INVALID,
                "Use none, accel or rit for the fan attribute on this beam",
            ))
        }
    }
    Ok(())
}

struct BeamEdges {
    joins: [bool; 8],
    hooks: Vec<(usize, Mark)>,
}

#[derive(Default)]
struct PrimaryBeam {
    styles: Vec<BeamStyle>,
    hooks: Vec<HookStyle>,
    hidden_end: Option<Diagnostic>,
    lost_links: Vec<Diagnostic>,
}

impl PrimaryBeam {
    fn emit(mut self, out: &mut Output) {
        if let Some(notice) = self.hidden_end.filter(|_| !self.styles.is_empty()) {
            for row in &mut self.styles {
                row.depth = Some(0);
            }
            self.hooks.clear();
            out.notices.push(notice);
        } else {
            out.notices.append(&mut self.lost_links);
        }
        if !self.styles.is_empty() {
            out.appearance
                .beam
                .get_or_insert_with(Vec::new)
                .extend(self.styles);
        }
        if !self.hooks.is_empty() {
            out.appearance
                .hook
                .get_or_insert_with(Vec::new)
                .extend(self.hooks);
        }
    }
}

/// MusicXML specifies independent begin/continue/end claims per beam level.
#[derive(Default)]
pub(super) struct Lane {
    active: [bool; 8],
    survives: [bool; 8],
    primary: Option<PrimaryBeam>,
}

impl Lane {
    pub(super) fn gap(
        &mut self,
        node: Xml<'_, '_>,
        in_tuplet: bool,
        out: &mut Output,
    ) -> Result<()> {
        let width = value(node, "type")
            .and_then(common::durations::written_type)
            .and_then(mujson_core::written_value_beam_levels)
            .unwrap_or(0) as usize;
        let marks = BeamMarks::read(node, width, out)?;
        let levels = self.levels(&marks, 0, true);
        let edges = self.walk(node, &marks, levels, true)?;
        if matches!(marks.levels[0], Some(Mark::Start | Mark::End)) {
            self.primary
                .get_or_insert_with(PrimaryBeam::default)
                .hidden_end
                .get_or_insert_with(|| {
                    xml::notice(
                        node,
                        MUSICXML_BEAM_ENDPOINT_LOSS,
                        "The beam starts or ends on a hidden notehead. Left out the beam on the \
                         remaining notes",
                    )
                });
        }
        if !self.active[0] {
            if let Some(primary) = self.primary.take() {
                primary.emit(out);
            }
        }

        for (index, edge) in edges.joins.iter().enumerate() {
            let written_join = marks.levels[index] == Some(Mark::Join);
            self.survives[index] &= (in_tuplet || written_join) && *edge && self.active[index];
        }
        Ok(())
    }

    fn levels(&self, marks: &BeamMarks<'_, '_>, written: usize, rest: bool) -> usize {
        if rest {
            let open = self.active.iter().take_while(|&&active| active).count();
            marks
                .levels
                .iter()
                .rposition(Option::is_some)
                .map_or(open, |i| (i + 1).max(open))
        } else {
            written
        }
    }

    fn walk(
        &mut self,
        source: Xml<'_, '_>,
        marks: &BeamMarks<'_, '_>,
        levels: usize,
        rest: bool,
    ) -> Result<BeamEdges> {
        let mut joins = [false; 8];
        let mut hooks = Vec::new();
        for (index, (edge, active)) in joins.iter_mut().zip(&mut self.active).enumerate() {
            let mark = marks.levels[index].or_else(|| (rest && *active).then_some(Mark::Join));
            match (*active, mark) {
                (false, None) => {}
                (false, Some(Mark::Start)) if index < levels => *active = true,
                (true, Some(Mark::Join)) if index < levels => *edge = true,
                (true, Some(Mark::End)) if index < levels => {
                    *edge = true;
                    *active = false;
                }
                (false, Some(side @ (Mark::HookLeft | Mark::HookRight)))
                    if index > 0 && index < levels =>
                {
                    hooks.push((index + 1, side));
                }
                _ => {
                    return Err(at(
                        source,
                        INVALID,
                        "The beams on this note do not fit its note value or the preceding \
                         beams in this voice. Check where each beam begins, continues and ends",
                    ));
                }
            }
        }
        if joins.windows(2).any(|siblings| !siblings[0] && siblings[1])
            || self
                .active
                .windows(2)
                .any(|siblings| !siblings[0] && siblings[1])
        {
            return Err(at(
                source,
                INVALID,
                "This shorter beam goes beyond the main beam. Keep it within the main beam",
            ));
        }
        Ok(BeamEdges { joins, hooks })
    }

    pub(super) fn write<'a, 'i>(
        &mut self,
        leader: Xml<'a, 'i>,
        heads: &mut [SourceHead<'a, 'i>],
        part: &PartReader<'_, '_, '_>,
        value: &str,
        grace_index: Option<usize>,
        out: &mut Output,
    ) -> Result<()> {
        let rep = notation::representative(heads);
        let written = mujson_core::written_value_beam_levels(value).unwrap_or(0) as usize;
        let mut marks = BeamMarks {
            levels: [None; 8],
            element: None,
        };
        let hidden_leader = !heads.iter().any(|head| head.xml == leader);
        if hidden_leader {
            marks.merge(BeamMarks::read(leader, written, out)?)?;
        }
        let lost_leader = hidden_leader && matches!(marks.levels[0], Some(Mark::Start | Mark::End));
        for head in heads.iter() {
            marks.merge(BeamMarks::read(head.xml, written, out)?)?;
        }
        let source = marks.element.unwrap_or(heads[rep].xml);
        let rest = mujson_core::NoteKind::of(&heads[rep].head.note) == mujson_core::NoteKind::Rest;
        let levels = self.levels(&marks, written, rest);
        let edges = self.walk(source, &marks, levels, rest)?;
        let depth = edges
            .joins
            .iter()
            .zip(self.survives)
            .take_while(|(edge, survives)| **edge && *survives)
            .count() as u32;
        self.survives = self.active;
        let hooks: Vec<_> = edges
            .hooks
            .into_iter()
            .filter(|(_, side)| match side {
                Mark::HookLeft => depth > 0,
                Mark::HookRight => self.active[0],
                _ => unreachable!("hook type"),
            })
            .collect();
        let mut rows = self.primary.take().unwrap_or_default();
        if lost_leader {
            rows.hidden_end.get_or_insert_with(|| {
                xml::notice(
                    leader,
                    MUSICXML_BEAM_ENDPOINT_LOSS,
                    "The beam starts or ends on a hidden notehead. Left out the beam on the \
                     remaining notes",
                )
            });
        }
        if edges.joins.iter().filter(|&&joined| joined).count() > depth as usize {
            rows.lost_links.push(xml::notice(
                source,
                MUSICXML_BEAM_ENDPOINT_LOSS,
                "Left out the part of the beam that joins these notes across a gap in the printed \
                 beams",
            ));
        }
        let main_depth = grace_index.is_none() && levels > 0 && part.source_measured_beams;
        let grace_depth = grace_index.is_some_and(|index| index > 0)
            && (marks.element.is_some() || part.source_has_beams && levels > 0);
        let beam_style = main_depth || grace_depth || depth > 0;
        if beam_style || !hooks.is_empty() {
            let id = heads[rep].name(&part.id, part.source_names);
            if beam_style {
                rows.styles.push(BeamStyle {
                    of: id.clone(),
                    depth: Some(depth),
                    color: None,
                    size: None,
                });
            }
            for (level, side) in hooks {
                rows.hooks.push(HookStyle {
                    of: id.clone(),
                    level: level as u32,
                    side: Some(if side == Mark::HookLeft {
                        HookSide::Left
                    } else {
                        HookSide::Right
                    }),
                    color: None,
                    size: None,
                });
            }
            heads[rep].head.id = Some(id);
        }
        if grace_index.is_none() && self.active[0] {
            self.primary = Some(rows);
        } else {
            rows.emit(out);
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<()> {
        if self.active.iter().any(|&active| active) {
            return Err(xml::failure(
                UNSUPPORTED_MUSICXML_BEAM_SCOPE,
                None,
                "A beam in this score has no end. Mark its end on the last note of the group",
            ));
        }
        Ok(())
    }
}
