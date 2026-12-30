//! MuseScore 4 main score, read in staff order.
use crate::codes::*;
use crate::common::{self, local, names::SourceNames, push, source::Origins, Position};
use crate::xml::{self, at, child, children, elements, number, value, Result};
use crate::{ImportOptions, Imported};
use mujson_core::schema::*;
use mujson_core::{Diagnostic, Rational, FORMAT_VERSION};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

mod accidentals;
mod admission;
mod arpeggios;
mod beams;
mod beats;
mod context;
mod cursor;
mod curves;
mod dynamics;
mod fingering;
mod harmony;
mod header;
mod hidden_notes;
mod lines;
mod lyrics;
mod marks;
mod metronome;
mod notes;
mod ornaments;
mod ossias;
mod page;
mod pedals;
mod percussion;
mod placement;
mod printed;
mod rhythm;
mod routes;
mod signs;
mod tablature;
mod ties;
mod typeface;
mod writing;

type Xml<'a, 'i> = Node<'a, 'i>;
const INVALID: &str = INVALID_MUSESCORE;
const UNSUP: &str = UNSUPPORTED_MUSESCORE_CONTENT;

/// MuseScore numbers pitches in fifths starting at F. Return the written
/// name and its semitones from C, retaining spelling across octave boundaries.
fn spelling(tpc: i32) -> Option<(String, i32)> {
    if !(-1..=33).contains(&tpc) {
        return None;
    }
    let step = (tpc - 13).rem_euclid(7) as usize;
    let alter = (tpc - 13).div_euclid(7);
    let (letter, natural) = [
        ("F", 5),
        ("C", 0),
        ("G", 7),
        ("D", 2),
        ("A", 9),
        ("E", 4),
        ("B", 11),
    ][step];
    let accidental = mujson_core::accidental_spelling(alter)?;
    Some((format!("{letter}{accidental}"), natural + alter))
}

fn hidden(node: Xml<'_, '_>) -> bool {
    value(node, "visible") == Some("0")
}
fn integer(node: Xml<'_, '_>, tag: &'static str) -> Result<i32> {
    number(node, tag, INVALID)?.ok_or_else(|| {
        at(
            node,
            INVALID,
            match tag {
                "pitch" => "Give this note a pitch",
                "tpc" => "Check the spelling of this pitch",
                _ => "A number is missing here. Check the value in the score",
            },
        )
    })
}
fn fraction(node: Xml<'_, '_>, raw: &str) -> Result<Rational> {
    let (n, d) = raw.split_once('/').unwrap_or((raw, "1"));
    let bad = || {
        at(
            node,
            INVALID,
            "Check the length or position in this measure",
        )
    };
    Rational::new(n.parse().map_err(|_| bad())?, d.parse().map_err(|_| bad())?).map_err(|_| bad())
}
fn printed(raw: &str) -> String {
    let mut text = mujson_core::PrintedText::default();
    common::pages::append(&mut text, raw, mujson_core::Emphasis::Plain);
    text.to_string()
}

fn visible_text(node: Xml<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|x| x.text())
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Default)]
struct Reader<'a, 'i> {
    input: Source<'a, 'i>,
    carry: AcrossBars<'a, 'i>,
    pending: Pending<'a, 'i>,
    out: Output<'a>,
}

#[derive(Default)]
struct Source<'a, 'i> {
    sites: xml::Positions,
    strings: BTreeMap<usize, u32>,
    sheet: typeface::Sheet,
    options: ImportOptions,
    lengths: Vec<Rational>,
    bar_flags: Vec<u32>,
    staffs: Vec<Track<'a, 'i>>,
}

#[derive(Default)]
struct AcrossBars<'a, 'i> {
    beat_cuts: Vec<Option<beats::Cuts>>,
    lane_edges: BTreeMap<(usize, usize), beams::Boundary>,
    octaves: BTreeMap<(usize, Position), lines::Shift>,
    grace_links: Vec<GraceLink>,
    ties: ties::Links,
    curves: curves::Curves<'a, 'i>,
}

#[derive(Default)]
struct Pending<'a, 'i> {
    controls: Vec<common::navigation::Control<'a, 'i>>,
    verses: lyrics::Verses<'a, 'i>,
    dynamics: dynamics::Dynamics<'a, 'i>,
    pedals: Vec<pedals::Stroke<'a, 'i>>,
    omitted: BTreeMap<(String, String), (Xml<'a, 'i>, usize)>,
    sides: BTreeMap<String, placement::Side>,
    lanes: Vec<beams::Lane>,
    activity: beams::Activity,
    accidentals: BTreeMap<String, (AccidentalStyle, Xml<'a, 'i>)>,
    arps: Vec<arpeggios::Roll<'a, 'i>>,
    columns: BTreeMap<(usize, usize, Rational), Vec<(i32, String)>>,
    text_faces: BTreeMap<usize, typeface::Face>,
}

#[derive(Default)]
struct Output<'a> {
    names: SourceNames<'a>,
    origins: Origins,
    notices: Vec<Diagnostic>,
    measures: Vec<Measure>,
    drums: Vec<Instrument>,
    appearance: Appearance,
    signs: Spans,
}

type GraceLink = (usize, String, Vec<Grace>, (usize, usize));
struct Track<'a, 'i> {
    id: String,
    part: String,
    vocal: Option<bool>,
    tab: bool,
    showing: bool,
    extra_rhythm: bool,
    kit: Option<percussion::Kit<'a, 'i>>,
    bars: Vec<Xml<'a, 'i>>,
    voices: Vec<String>,
    first: usize,
    count: usize,
}

pub(super) fn read(
    root: Xml<'_, '_>,
    options: ImportOptions,
    style: Option<&[u8]>,
) -> Result<Imported> {
    if !root.has_tag_name("museScore") {
        return Err(at(root, INVALID, "This archive needs a MuseScore score"));
    }
    if root.attribute("version").and_then(|v| v.split('.').next()) != Some("4") {
        return Err(at(
            root,
            UNSUPPORTED_MUSESCORE_VERSION,
            "Open and save this score in MuseScore 4 before importing it",
        ));
    }
    if children(root, "Score").count() > 1 {
        return Err(at(root, INVALID, "Keep one main score in the file"));
    }
    let source = child(root, "Score").ok_or_else(|| at(root, INVALID, "This file has no score"))?;
    let mut reader = Reader {
        input: Source {
            sites: xml::Positions::new(root),
            strings: BTreeMap::new(),
            sheet: typeface::Sheet::load(style, source)?,
            options,
            ..Source::default()
        },
        ..Reader::default()
    };
    let result = reader.score(root, source);
    crate::common::notices::shorten(root, &mut reader.out.notices);
    let score = match result {
        Ok(read) => read.score,
        Err(mut err) => {
            for diag in &mut err.diagnostics {
                if diag.origin == mujson_core::DiagnosticOrigin::ImportedMujson {
                    diag.origin = mujson_core::DiagnosticOrigin::Mujson;
                    diag.location = Some(xml::location(source));
                }
                if diag.pointer.starts_with("/music/spans/tie/")
                    && matches!(
                        diag.code,
                        mujson_core::codes::INVALID_PRINTED_TIE | mujson_core::codes::INVALID_TIE
                    )
                {
                    (diag.code, diag.message) = if diag.code == mujson_core::codes::INVALID_TIE {
                        (
                            UNSUPPORTED_MUSESCORE_CONTENT,
                            "This tie has no continuous path through the notes read so far. \
                         Check the tie and any repeat or jump between its two ends."
                                .into(),
                        )
                    } else {
                        (
                            INVALID_MUSESCORE,
                            "This printed tie does not reach the next note of the same pitch. \
                         Check both ends of the tie."
                                .into(),
                        )
                    };
                    diag.pointer.clear();
                }
                if let Some((staff, measure)) = reader.site(&diag.pointer) {
                    diag.message
                        .push_str(&format!(" Check measure {measure}, staff {staff}."));
                }
            }
            err.diagnostics.extend(reader.out.notices);
            return Err(err);
        }
    };
    crate::common::notices::short_measures(&score, &mut reader.out.notices);
    crate::finish(score, options, &reader.out.names, reader.out.notices)
}

impl<'a, 'i> Reader<'a, 'i> {
    fn score(&mut self, root: Xml<'a, 'i>, source: Xml<'a, 'i>) -> Result<mujson_core::Read> {
        let doc = self.build(source)?;
        let mut doc = self.settle_beams(doc, root)?;
        self.merge_curves(&mut doc, root);
        let checked = self.out.origins.check(doc, root)?;
        let styled = self.decorate(checked, root)?;
        Ok(self.ossias(styled, source))
    }

    fn merge_curves(&mut self, doc: &mut Document, root: Xml<'_, '_>) {
        common::doubles::merge(
            doc,
            root,
            &self.out.names,
            &mut self.out.origins,
            &mut self.out.notices,
        )
    }

    fn site(&self, pointer: &str) -> Option<(usize, usize)> {
        let mut path = pointer.strip_prefix("/music/measures/")?.split('/');
        let m = path.next()?.parse::<usize>().ok()?;
        if path.next()? != "voices" {
            return None;
        }
        let name = path.next()?;
        let staff = self
            .input
            .staffs
            .iter()
            .position(|v| v.voices.iter().any(|id| id == name))?;
        Some((staff + 1, m.checked_add(1)?))
    }

    fn build(&mut self, source: Xml<'a, 'i>) -> Result<Document> {
        admission::check(source, &mut self.out.notices)?;
        let mut parts = self.parts(source)?;
        self.groups(source);
        let facts = self.bars()?;
        self.read_parts(source, &mut parts)?;
        let routes = self.read_routes()?;
        common::positions::assign_measure_numbers(facts, routes.as_ref(), &mut self.out.measures)?;
        let lyrics = self.finish_lyrics(source, routes.as_ref())?;
        self.report_omissions();
        self.finish_curves()?;
        self.finish_rolls()?;
        self.normalize_context();
        self.common_barlines();
        self.carry.ties.resolve(
            &mut self.out.origins,
            &mut self.out.appearance,
            &mut self.out.notices,
            &mut self.out.signs,
        )?;
        self.document(source, parts, routes, lyrics)
    }

    fn read_parts(&mut self, source: Xml<'a, 'i>, parts: &mut [Part]) -> Result<()> {
        self.carry.beat_cuts = (0..self.input.staffs.len()).map(|_| None).collect();
        let mut stretch = vec![Rational::ONE; self.input.staffs.len()];
        let mut index = 0;
        // Fret conflicts and unsafe second views are source errors, even
        // when an unrelated voice would fail later in the notation pass.
        let mut first = 0;
        let mut plans = vec![];
        for part in &mut *parts {
            let end = first + part.staves.len();
            plans.push(self.tablatures(part, first..end)?);
            first = end;
        }
        for (part, plan) in parts.iter_mut().zip(plans) {
            let end = index + part.staves.len();
            let mut previews = plan.into_iter();
            for m in 0..self.out.measures.len() {
                let mut copies = match previews.next() {
                    Some(copies) => copies,
                    None => self.preview(index..end, m, &stretch)?,
                };
                for (j, ratio) in stretch.iter_mut().enumerate().take(end).skip(index) {
                    self.staff_bar(j, m, ratio, &mut copies)?;
                }
            }
            if !self.out.drums.is_empty() {
                part.instruments = Some(std::mem::take(&mut self.out.drums));
            }
            index = end;
        }
        self.resolve_graces(source)?;
        self.finish_dynamics()?;
        self.finish_pedals()
    }

    fn report_omissions(&mut self) {
        for ((part, kind), (node, count)) in std::mem::take(&mut self.pending.omitted) {
            self.warn(
                node,
                IGNORED_HIDDEN_NOTATION,
                format!("Left out {count} unprinted {kind} in part {part}"),
            );
        }
    }

    fn document(
        &mut self,
        source: Xml<'a, 'i>,
        parts: Vec<Part>,
        routes: Option<Routes>,
        lyrics: Option<NamedRows<Vec<LyricLine>>>,
    ) -> Result<Document> {
        let spans =
            (self.out.signs != Spans::default()).then(|| std::mem::take(&mut self.out.signs));
        let metadata = header::metadata(source);
        self.frame_notices(source);
        let mut page_texts = self.texts(source)?;
        if page_texts.is_none() {
            page_texts = common::page_texts(&metadata, self.input.options);
        }
        Ok(Document {
            format_version: FORMAT_VERSION,
            derivation_rules: "standard/1".into(),
            metadata: (metadata != Metadata::default()).then_some(metadata),
            page_texts,
            music: Music {
                parts,
                measures: std::mem::take(&mut self.out.measures),
                spans,
                routes,
                omissions: None,
            },
            appearance: (self.out.appearance != Appearance::default())
                .then(|| std::mem::take(&mut self.out.appearance)),
            lyrics,
        })
    }

    fn resolve_graces(&mut self, source: Xml<'_, '_>) -> Result<()> {
        for (m, voice, notes, site) in self.carry.grace_links.drain(..) {
            let targets = self.out.measures[m]
                .voices
                .iter_mut()
                .flat_map(|v| &mut v.0)
                .filter(|(id, _)| *id == voice)
                .filter_map(|(_, items)| match items.first_mut()? {
                    Item::Note(n) if n.note != "rest" => Some(&mut n.graces),
                    Item::Chord(c) => Some(&mut c.graces),
                    _ => None,
                });
            let slot = crate::common::heads::grace_host(targets)
                .filter(|x| x.is_none())
                .ok_or_else(|| {
                    xml::failure(
                        UNSUP,
                        Some(site),
                        format!(
                            "Check the printed note for the grace group before measure {}",
                            m + 1
                        ),
                    )
                })?;
            *slot = Some(notes);
            self.out.notices.push(
                xml::notice(
                    source,
                    SOURCE_REPAIRED,
                    crate::common::heads::GRACE_ACROSS_BAR,
                )
                .with_location(site),
            );
        }
        Ok(())
    }

    fn warn(&mut self, node: Xml<'_, '_>, code: &'static str, message: impl Into<String>) {
        self.out.notices.push(
            Diagnostic::new(code, mujson_core::Severity::Info, "", message)
                .with_location(self.input.sites.at(node)),
        );
    }

    fn staff_bar(
        &mut self,
        index: usize,
        m: usize,
        stretch: &mut Rational,
        copies: &mut hidden_notes::Preview<'a, 'i>,
    ) -> Result<()> {
        if self.input.staffs[index].showing {
            return Ok(());
        }
        let bar = self.input.staffs[index].bars[m];
        let first_lane = self.pending.lanes.len();
        self.pending.activity = beams::Activity::default();
        if index == 0 {
            self.out
                .origins
                .record(format!("/music/measures/{m}"), None, bar);
        }
        for (v, voice) in children(bar, "voice").enumerate() {
            let mut line = rhythm::VoiceReader::new(
                index,
                m,
                v,
                cursor::Cursor::new(*stretch, self.input.lengths[m]),
                copies,
            );
            let items = line
                .read(self, voice)
                .map_err(|e| line.place(0, None).locate(e, xml::location(voice)))?;
            *stretch = line.cursor.stretch;
            if !items.is_empty() {
                let id = self.input.staffs[index]
                    .voices
                    .get(v)
                    .ok_or_else(|| at(voice, INVALID, "Check the voice number"))?
                    .clone();
                self.out
                    .origins
                    .record(format!("/music/measures/{m}/voices/{id}"), None, voice);
                let voices = self.out.measures[m]
                    .voices
                    .get_or_insert_with(|| NamedRows(vec![]));
                voices.0.push((id, items));
            }
        }
        self.pending
            .activity
            .mark(&mut self.pending.lanes[first_lane..]);
        Ok(())
    }
}
