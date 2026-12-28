use super::*;
use crate::budget::Findings;
use crate::codes::*;
use crate::semantic::{lyrics, Head};
use crate::{input::child, message, GraceAttachment, ItemIndex, VoiceIndex};

impl RouteModel {
    pub(super) fn check_times(
        &mut self,
        document: &crate::Document,
        ctx: &mut Context<'_>,
    ) -> Result<()> {
        let mut notices = Findings::default();
        let mut diagnostics = Findings::default();
        let index = &ctx.index;
        for (measure, voice, item) in items(index) {
            let row = document
                .rhythm_at(&item.pointer)
                .expect("indexed rhythmic item");
            let (times, of) = row.passes();
            let Some(times) = times else { continue };
            let at = RouteCut {
                measure,
                offset: item.onset,
            };
            if self.ossias.restricts_times(voice, at, index) {
                diagnostics.push(Fault::new(
                    OSSIA_TIMES_NOT_ALLOWED,
                    child(item.pointer.as_str(), "times"),
                    "This voice belongs to an ossia or can be replaced by one here, so its notes cannot \
                     have \"times\".",
                ));
            }
            let owner = self.owner_of(of, at, index);
            if of.is_some() && owner.is_none() {
                diagnostics.push(Fault::new(
                    INVALID_NOTE_REPEAT_OWNER,
                    child(item.pointer.as_str(), "of"),
                    "\"of\" names a repeat that does not contain this note. Name one around it, or leave \
                     \"of\" out.",
                ));
                continue;
            }
            let reachable = self.reachable_passes(at, owner, true);
            let selected: Numbers = times.iter().copied().collect();
            let representative = item.representative.and_then(|i| item.heads.get(i));
            let (pointer, name) = representative.map_or_else(
                || (item.pointer.as_str().to_owned(), None),
                |head| {
                    (
                        head.pointer.clone(),
                        row.head(head.position.head.unwrap())
                            .and_then(|head| head.id.map(str::to_owned)),
                    )
                },
            );
            if !selected.is_subset(&reachable) {
                notices.push(Warning {
                    code: NOTE_TIMES_EXCEED_ROUTE,
                    kind: "note_times_exceed_route",
                    pointer,
                    measure,
                    event: name,
                    message: message::passes_missing(
                        &format!("This {} is played", item_noun(item)),
                        times,
                        &reachable,
                    ),
                    related: Vec::new(),
                });
            }
            let reaches = |visit: &Visit| {
                let tail = |grace: &ItemIndex| matches!(grace.grace, Some(GraceAttachment::After(host)) if std::ptr::eq(&voice.items[host], item));
                visit.reaches(at, true)
                    || visit.from < item.end && item.end <= visit.to && voice.items.iter().any(tail)
            };
            let limited = self
                .readings()
                .flat_map(|reading| reading.visits_to(measure))
                .filter(|visit| reaches(visit))
                .filter_map(|visit| visit.printed_pass(owner))
                .any(|pass| !selected.contains(&pass));
            self.item_passes.insert(
                item.pointer.clone(),
                super::readings::ItemPasses {
                    owner,
                    times: selected,
                    limited,
                },
            );
        }
        for (i, tremolo) in document
            .music
            .spans
            .iter()
            .flat_map(|spans| spans.tremolo.iter().flatten())
            .enumerate()
        {
            if tremolo.to.as_deref().is_some_and(|to| {
                [tremolo.from.as_str(), to].into_iter().any(|name| {
                    let Some(at) = index.written_position(name) else {
                        return false;
                    };
                    let Some(voice) = index.measures()[at.measure]
                        .voices
                        .iter()
                        .find(|voice| Some(index.rank(&voice.name)) == at.voice)
                    else {
                        return false;
                    };
                    voice
                        .items
                        .get(at.item.unwrap_or(usize::MAX))
                        .is_some_and(|item| self.item_passes.contains_key(&item.pointer))
                })
            }) {
                diagnostics.push(Fault::new(
                    INVALID_MEASURED_TREMOLO,
                    child("/music/spans/tremolo", i),
                    "This tremolo is between two notes, and they have \"times\". Only a tremolo on one note can.",
                ));
            }
        }
        // A jump is reported when, on one of its written arrival numbers, no
        // reading takes it: the arrival is not reached, or an earlier jump at
        // the same cut is taken on it.
        for (i, jump) in self.jumps.iter().enumerate() {
            let arrivals: Numbers = self
                .readings()
                .flat_map(|reading| &reading.jump_arrivals[i])
                .copied()
                .collect();
            if !jump.times.is_subset(&arrivals) {
                notices.push(Warning {
                    code: UNREACHABLE_JUMP_POINT,
                    kind: "jump_times_exceed_route",
                    pointer: jump.pointer.clone(),
                    measure: jump.from.measure,
                    event: jump.id.clone(),
                    message: jump_message(&jump.times, &arrivals),
                    related: Vec::new(),
                });
            }
        }
        for omission in &self.omissions {
            let Some(times) = &omission.times else {
                continue;
            };
            let reachable =
                self.reachable_passes(omission.from.incoming(index), omission.repeat, true);
            if !times.is_subset(&reachable) {
                notices.push(Warning {
                    code: OMISSION_TIMES_EXCEED_ROUTE,
                    kind: "omission_times_exceed_route",
                    pointer: omission.pointer.clone(),
                    measure: omission.from.measure,
                    event: omission.id.clone(),
                    message: message::passes_missing(
                        "This passage may be left out",
                        times,
                        &reachable,
                    ),
                    related: Vec::new(),
                });
            }
        }
        for (measure, bar) in document.music.measures.iter().enumerate() {
            for row in bar
                .directions
                .iter()
                .flat_map(crate::schema::Directions::records)
            {
                let at = index.cut_in_measure(measure, row.at);
                let path = format!(
                    "/music/measures/{measure}/directions/{}/{}",
                    row.kind, row.row
                );
                self.check_owner_of(
                    row.of,
                    at,
                    index,
                    INVALID_DIRECTION_PASSES,
                    &path,
                    &mut diagnostics,
                );
                if let Some(times) = row.times {
                    let owner = self.owner_of(row.of, at, index);
                    if (row.of.is_none() || owner.is_some())
                        && !times
                            .iter()
                            .all(|pass| self.reachable_passes(at, owner, false).contains(pass))
                    {
                        notices.push(Warning {
                            code: DIRECTION_TIMES_EXCEED_ROUTE,
                            kind: "direction_times_exceed_route",
                            pointer: path,
                            measure,
                            event: row.id.map(str::to_owned),
                            message: message::passes_missing(
                                "This direction applies",
                                times,
                                &self.reachable_passes(at, owner, false),
                            ),
                            related: Vec::new(),
                        });
                    }
                }
            }
        }
        for (i, row) in document
            .music
            .spans
            .iter()
            .flat_map(|spans| spans.hairpin.iter().flatten())
            .enumerate()
        {
            let at: RouteCut = index.cut(&row.from).unwrap().into();
            let path = child("/music/spans/hairpin", i);
            self.check_owner_of(
                row.of.as_ref(),
                at,
                index,
                INVALID_HAIRPIN_TIMES,
                &path,
                &mut diagnostics,
            );
            if let Some(times) = &row.times {
                let owner = self.owner_of(row.of.as_ref(), at, index);
                let reachable = self.reachable_passes(at, owner, false);
                if (row.of.is_none() || owner.is_some())
                    && !times.iter().all(|pass| reachable.contains(pass))
                {
                    notices.push(Warning {
                        code: DIRECTION_TIMES_EXCEED_ROUTE,
                        kind: "direction_times_exceed_route",
                        pointer: path,
                        measure: at.measure,
                        event: row.id.clone(),
                        message: message::passes_missing("This hairpin applies", times, &reachable),
                        related: Vec::new(),
                    });
                }
            }
        }
        for notice in notices.finish()? {
            notice.report(ctx);
        }
        ctx.diagnostics.append(diagnostics);
        Ok(())
    }

    /// The records whose `times` hold every pass on which some reading reaches them and no other,
    /// and so leave nothing out in any reading.
    pub(crate) fn idle_times(&self, document: &crate::Document, index: &Index) -> BTreeSet<String> {
        let mut idle = BTreeSet::new();
        for (measure, _, item) in items(index) {
            let at = RouteCut {
                measure,
                offset: item.onset,
            };
            if self.item_passes.get(&item.pointer).is_some_and(|passes| {
                !passes.limited && self.reachable_passes(at, passes.owner, true) == passes.times
            }) {
                idle.insert(item.pointer.clone());
            }
        }
        let mut anchored = |path, times: Option<&[u32]>, of, at| {
            let reached = self.reachable_passes(at, self.owner_of(of, at, index), false);
            if times.is_some_and(|times| reached == times.iter().copied().collect()) {
                idle.insert(path);
            }
        };
        for (measure, bar) in document.music.measures.iter().enumerate() {
            let rows = bar.directions.iter();
            for row in rows.flat_map(crate::schema::Directions::records) {
                let at = index.cut_in_measure(measure, row.at);
                let list = format!("/music/measures/{measure}/directions/{}", row.kind);
                anchored(child(&list, row.row), row.times, row.of, at);
            }
        }
        let hairpins = document.music.spans.iter();
        for (i, row) in hairpins
            .flat_map(|spans| spans.hairpin.iter().flatten())
            .enumerate()
        {
            let at = index.cut(&row.from).expect("a checked cut").into();
            let path = child("/music/spans/hairpin", i);
            anchored(path, row.times.as_deref(), row.of.as_ref(), at);
        }
        for (i, omission) in self.omissions.iter().enumerate() {
            let reached =
                self.reachable_passes(omission.from.incoming(index), omission.repeat, true);
            // It counts its passes at its start, which a jump into the middle does not reach.
            let active = |reading: &Reading| {
                omission.heads.iter().all(|&head| {
                    let at = Head::indexed(index, head).cut();
                    let mut visits = reading.occurrences_to(at.measure);
                    visits.all(|(visit, reached)| {
                        !reached.reaches(at, true) || reading.omission_visits[i].contains(&visit)
                    })
                })
            };
            if omission.times.as_ref() == Some(&reached) && self.readings().all(active) {
                idle.insert(omission.pointer.clone());
            }
        }
        idle
    }

    /// The route of every combination of route choices, the printed one
    /// first. Content choices do not change routes, so these reach every pass
    /// that any reading reaches (choices, Section 1.2).
    pub(crate) fn readings(&self) -> impl Iterator<Item = &Reading> {
        std::iter::once(&self.default).chain(self.alternatives.iter().map(|(_, r)| r))
    }

    /// The passes (of `owner`, or visit ordinals) on which some reading reaches
    /// the cut; `onset` as in [`Visit::reaches`].
    pub(crate) fn reachable_passes(
        &self,
        at: RouteCut,
        owner: Option<usize>,
        onset: bool,
    ) -> Numbers {
        self.readings()
            .flat_map(|reading| reading.reachable_passes(at, owner, onset))
            .collect()
    }

    pub(crate) fn check_owner_of(
        &self,
        of: Option<&[String; 2]>,
        at: RouteCut,
        index: &Index,
        code: &'static str,
        path: &str,
        out: &mut Findings<Fault>,
    ) {
        if of.is_some() && self.owner_of(of, at, index).is_none() {
            Self::owner_error(code, path, out);
        }
    }

    fn owner_error(code: &'static str, path: &str, out: &mut Findings<Fault>) {
        out.push(Fault::new(
            code,
            child(path, "of"),
            "\"of\" names a repeat that does not contain this place. Name one around it, or leave \"of\" \
             out.",
        ));
    }
}

fn item_noun(item: &ItemIndex) -> &'static str {
    match item.heads.as_slice() {
        [head] if head.kind == RecordKind::Rest => "rest",
        [_] => "note",
        _ => "chord",
    }
}

fn jump_message(times: &Numbers, arrivals: &Numbers) -> String {
    let missing = times.difference(arrivals).copied();
    let numbers: Vec<_> = missing.take(6).map(|time| time.to_string()).collect();
    format!(
        "This jump is never taken on arrival {}: the music does not come here so often, or another \
         jump is taken first.",
        message::join(numbers, "or")
    )
}

pub(crate) fn items(index: &Index) -> impl Iterator<Item = (usize, &VoiceIndex, &ItemIndex)> {
    index
        .measures()
        .iter()
        .enumerate()
        .flat_map(|(measure, bar)| {
            bar.voices.iter().flat_map(move |voice| {
                voice
                    .items
                    .iter()
                    .filter(|item| item.grace.is_none() && !item.heads.is_empty())
                    .map(move |item| (measure, voice, item))
            })
        })
}

/// A lyric line that can be sung, with the measures of its range.
pub(crate) struct SungLine<'a> {
    pub(crate) record: &'a crate::schema::LyricLine,
    /// The position of the line in the list of its part, from 1.
    pub(crate) position: usize,
    first: usize,
    last: usize,
    pub(crate) group: usize,
    /// The number of the line in its group.
    number: u32,
    pub(crate) role: LineRole,
    pub(crate) path: String,
    /// The measures in which a syllable of the line begins.
    pub(crate) worded: BTreeSet<usize>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum LineRole {
    /// It uses its default round beside another such line of its group.
    Verse,
    /// It uses its default round and stands beside no other such line.
    Alone,
    /// It has passes of its own.
    Refrain,
}

impl SungLine<'_> {
    fn meets(&self, other: &Self) -> bool {
        self.first <= other.last && other.first <= self.last
    }
}

/// The lyric lines and their roles in a strophic repeat (core, Section 13.5).
pub(crate) fn sung_lines<'a>(document: &'a crate::Document, index: &Index) -> Vec<SungLine<'a>> {
    // The passes are not known before the repeat: a later syllable in the voice
    // ends an extender whatever its passes.
    let extents = lyrics::extents(document, index, |_, _, _| lyrics::Passes::Every);
    let numbers = lyrics::Rounds::new(document, index, &vec![vec![]; index.measures().len()]);
    let mut groups = BTreeMap::new();
    let mut lines = Vec::new();
    for (part, i, line) in document.lyric_records() {
        let path = child(&child("/lyrics", part), i);
        let worded: BTreeSet<_> = lyrics::singable(line, index)
            .map(|note| note.cut().measure)
            .collect();
        let mut measures = worded.clone();
        measures.extend(lyrics::extender_measures(&extents, &path));
        let range = measures.first().copied().zip(measures.last().copied());
        let Some(((first, last), number)) = range.zip(numbers.number(part, i)) else {
            continue;
        };
        let next = groups.len();
        let group = *groups.entry(lyrics::group(part, line)).or_insert(next);
        let default = line.times.as_ref().is_none_or(|times| *times == [number]);
        let role = if default && line.of.is_none() {
            LineRole::Alone
        } else {
            LineRole::Refrain
        };
        lines.push(SungLine {
            record: line,
            position: i + 1,
            first,
            last,
            group,
            number,
            role,
            path,
            worded,
        });
    }
    // A line is a verse only beside another one of its group.
    let beside = |a: &SungLine<'_>| {
        a.role != LineRole::Refrain
            && lines.iter().any(|b| {
                b.role != LineRole::Refrain
                    && b.group == a.group
                    && b.number != a.number
                    && a.meets(b)
            })
    };
    let beside: Vec<_> = lines.iter().map(beside).collect();
    for (line, _) in lines.iter_mut().zip(beside).filter(|(_, beside)| *beside) {
        line.role = LineRole::Verse;
    }
    lines
}

/// Rule `strophic_repeat` (core, Section 13.5).
pub(super) fn strophic(document: &crate::Document, index: &Index) -> Result<Option<Repeat>> {
    if document.music.routes.as_ref().is_some_and(|routes| {
        routes.repeat.as_ref().is_some_and(|rows| !rows.is_empty())
            || routes.target.as_ref().is_some_and(|rows| !rows.is_empty())
            || routes.jump.as_ref().is_some_and(|rows| !rows.is_empty())
    }) {
        return Ok(None);
    }
    let lines = sung_lines(document, index);
    let role = |role| lines.iter().filter(move |line| line.role == role);
    let mut verses: Vec<_> = role(LineRole::Verse).collect();
    verses.sort_by_key(|verse| (verse.first, verse.group));
    let Some((first, mut last)) = verses.first().map(|verse| (verse.first, verse.last)) else {
        return Ok(None);
    };
    let mut proposals = BTreeMap::new();
    for verse in &verses {
        if verse.first > last {
            let message = format!(
                "The verses of this line begin after those before them have ended, with {}. Without a \
                 written repeat all verses must be over one passage; write the repeats in \"routes\".",
                index.describe(last)
            );
            return Err(Fault::new(
                INCONSISTENT_STROPHIC_PASSES,
                &verse.path,
                message,
            ));
        }
        last = last.max(verse.last);
        let number = proposals.entry(verse.group).or_insert(verse.number);
        *number = verse.number.max(*number);
    }
    let rounds = proposals[&verses[0].group];
    if let Some(verse) = verses.iter().find(|row| proposals[&row.group] != rounds) {
        let message = format!(
            "This line belongs to {} verses, and other lines of the score to {rounds}. All must have \
             the same number, or the repeat must be written in \"routes\".",
            proposals[&verse.group]
        );
        return Err(Fault::new(
            INCONSISTENT_STROPHIC_PASSES,
            &verse.path,
            message,
        ));
    }
    let refrains = role(LineRole::Refrain).filter(|row| proposals.contains_key(&row.group));
    let (first, last) = refrains.fold((first, last), |(first, last), row| {
        (first.min(row.first), last.max(row.last))
    });
    Ok(Some(Repeat {
        first,
        last,
        rounds,
        kind: RepeatKind::Fixed,
        endings: vec![],
        print_start: default_repeat_print_start(first),
        id: None,
        pointer: String::new(),
    }))
}
