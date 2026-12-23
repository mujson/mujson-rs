use super::*;
use crate::harmony::ChordSymbol;
use crate::schema::{self, AppearanceRow::*, Clef, IndicationKind, Key, Segment, TimeForm};
use crate::{Meter, Rational, RecordKind, WrittenPosition};

pub(super) fn check(
    row: &Row<'_>,
    routes: &RouteModel,
    input: &Inputs<'_>,
    index: &Index,
) -> Result<()> {
    let document = input.document;
    let measure = || index.measure_ordinal(row.of);
    let exists = |found| {
        row.require(
            found,
            REF,
            "of",
            "This appearance address names no object of the score",
        )
    };
    match row.style {
        SpanStyle(style) => span(row, style, document, routes, index)?,
        SpanEndStyle(_) => {
            row.fields(&["line_end"], kind(row) == Some(IndicationKind::Line))?;
            exists(matches!(
                kind(row),
                Some(IndicationKind::Line | IndicationKind::Pedal)
            ))?;
        }
        PedalAppearance(_) => {
            let target = &document
                .music
                .spans
                .as_ref()
                .unwrap()
                .pedal
                .as_ref()
                .unwrap()[ordinal(row)];
            let style = presentation::effective_pedal_style(input, row.of, &target.part);
            row.fields(
                &["font", "enclosure"],
                target.kind == schema::PedalKind::Soft && style != schema::PedalStyle::Bracket,
            )?;
        }
        DisplayStaff(_) => {
            exists(matches!(
                kind(row),
                Some(
                    IndicationKind::Tempo
                        | IndicationKind::Rehearsal
                        | IndicationKind::Target
                        | IndicationKind::Jump
                        | IndicationKind::Hairpin
                        | IndicationKind::Line
                        | IndicationKind::Pedal
                        | IndicationKind::Dynamic
                )
            ))?;
        }
        RouteSignStyle(_) => {
            exists(kind(row) == Some(IndicationKind::Jump) || route_text(row, document).is_some())?
        }
        MarkStyle(style) => {
            exists(mark(row, document, index, style.mark).is_some())?;
            row.fields(
                &["font", "enclosure"],
                style.mark == crate::schema::MarkKind::String,
            )?;
            row.fields(
                &["with_natural"],
                style.mark == crate::schema::MarkKind::AccidentalMark,
            )?;
            row.fields(
                &["order"],
                !matches!(
                    style.mark,
                    schema::MarkKind::LetRing | schema::MarkKind::OtherArticulation
                ),
            )?;
        }
        OtherArticulationStyle(style) => {
            let entries = mark(row, document, index, schema::MarkKind::OtherArticulation)
                .and_then(schema::Mark::articulation_entries);
            exists(entries.is_some_and(|count| style.entry as usize <= count))?;
        }
        OrnamentAccidentalStyle(style) => {
            exists(
                mark(row, document, index, style.mark)
                    .and_then(|mark| {
                        mark.auxiliary_accidental(style.auxiliary == schema::AuxiliarySide::Lower)
                    })
                    .is_some(),
            )?;
        }
        FingeringStyle(style) => {
            exists(
                style.entry as usize
                    <= document
                        .head_at(row.target_path)
                        .and_then(|head| head.fingering)
                        .map_or(0, |text| text.split_whitespace().count()),
            )?;
        }
        BassFigureStyle(style) => {
            let measure: usize = row.target_path.split('/').nth(3).unwrap().parse().unwrap();
            let directions = document.music.measures[measure]
                .directions
                .as_ref()
                .unwrap();
            exists(
                style.figure as usize
                    <= directions.figured_bass.as_ref().unwrap()[ordinal(row)]
                        .figures
                        .len(),
            )?;
        }
        LyricStyle(style) => {
            exists(document.lyric_records().any(|(_, i, line)| {
                i + 1 == style.line as usize
                    && line
                        .syllables()
                        .any(|(_, _, syllable)| syllable.note_id == row.of)
            }))?;
        }
        TimeFormStyle(style) => time_form(row, document, style.form.as_ref(), index, measure())?,
        ClefStyle(style) => exists(clef_at(style, &document.music, index).is_some())?,
        KeyStyle(style) => exists(key_at(style, &document.music, index).is_some())?,
        TieStyle(style) => {
            exists(
                document
                    .music
                    .spans
                    .iter()
                    .flat_map(|spans| spans.tie.iter().flatten())
                    .any(|tie| tie.from == style.of && tie.to == style.to),
            )?;
            segments(
                row,
                &style.of,
                Some(&style.to),
                style.segments.as_deref(),
                routes,
                index,
                false,
            )?;
        }
        RepeatStyle(style) => {
            let end = index.measure_ordinal(&style.end);
            exists(
                routes
                    .repeats()
                    .iter()
                    .any(|repeat| Some(repeat.first) == measure() && Some(repeat.last) == end),
            )?;
        }
        EndingStyle(style) => {
            exists(
                routes
                    .repeats()
                    .iter()
                    .flat_map(|repeat| &repeat.endings)
                    .any(|ending| Some(ending.first) == measure()),
            )?;
            row.require(
                style.print_bracket != Some(false) || style.print_label != Some(false),
                BAD,
                "",
                "An ending must print its label or bracket",
            )?;
        }
        HarmonyStyle(_) => harmony(row, document)?,
        OssiaStyle(style) => row.require(
            style.size != Some(schema::NotationSize::GraceCue),
            BAD,
            "size",
            "An ossia admits full, cue and large sizes",
        )?,
        PositionStyle(style)
            if index
                .name(row.of)
                .is_some_and(|name| name.kind == RecordKind::Unpitched) =>
        {
            let pitch = crate::Pitch::parse(&style.pitch).unwrap().diatonic();
            row.require(
                (-16..=16).contains(&(pitch - 30)),
                BAD,
                "pitch",
                "Unpitched position exceeds sixteen half-lines",
            )?;
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn kind(row: &Row<'_>) -> Option<IndicationKind> {
    row.target_path.rsplit('/').nth(1)?.parse().ok()
}

pub(super) fn ordinal(row: &Row<'_>) -> usize {
    row.target_path
        .rsplit('/')
        .next()
        .unwrap()
        .parse()
        .expect("indexed target row")
}

pub(super) fn route_text<'a>(row: &Row<'_>, document: &'a Document) -> Option<&'a str> {
    let routes = document.music.routes.as_ref()?;
    match kind(row)? {
        IndicationKind::Jump => routes.jump.as_ref()?.get(ordinal(row))?.text.as_deref(),
        IndicationKind::Target => routes.target.as_ref()?.get(ordinal(row))?.text.as_deref(),
        _ => None,
    }
}

pub(super) fn mark<'a>(
    row: &Row<'_>,
    document: &'a Document,
    index: &Index,
    name: schema::MarkKind,
) -> Option<&'a schema::Mark> {
    let get = |list: &'a [schema::Mark]| list.iter().find(|mark| mark.kind() == name);
    if kind(row) == Some(IndicationKind::Barlines) {
        let measure: usize = row.target_path.split('/').nth(3)?.parse().ok()?;
        let barline = &document.music.measures[measure].barlines.as_ref()?[ordinal(row)];
        return get(barline.marks.as_deref()?);
    }
    get(document.head_at(row.target_path)?.marks).or_else(|| {
        let head = crate::semantic::Head::named(index, row.of)?;
        let rep = head.item.representative;
        (head.head.position.head == rep)
            .then(|| get(document.rhythm_at(&head.item.pointer)?.marks()))
            .flatten()
    })
}

pub(crate) fn clef_at<'a>(
    style: &schema::ClefStyle,
    music: &'a schema::Music,
    index: &Index,
) -> Option<&'a Clef> {
    let at = index.cut(&style.of)?;
    let rows = music.measures[at.measure].context.as_ref()?.clef.as_ref()?;
    rows.iter().find(|row| {
        row.staff == style.staff
            && index.cut_in_measure(at.measure, row.at.as_deref()).offset == at.offset
            && (at.offset != Rational::ZERO
                || (row.at.as_deref() == Some("0")) == style.of.ends_with("@0"))
    })
}

fn key_at<'a>(
    style: &schema::KeyStyle,
    music: &'a schema::Music,
    index: &Index,
) -> Option<&'a Key> {
    let at = index.cut(&style.of)?;
    let rows = music.measures[at.measure].context.as_ref()?.key.as_ref()?;
    rows.iter().find(|row| {
        row.scope == style.scope
            && index.cut_in_measure(at.measure, row.at.as_deref()).offset == at.offset
    })
}

fn time_form(
    row: &Row<'_>,
    document: &Document,
    form: Option<&TimeForm>,
    index: &Index,
    measure: Option<usize>,
) -> Result<()> {
    row.require(
        measure.is_some_and(|m| document.music.measures[m].time.is_some()),
        INVALID_TIME_FORM,
        "of",
        "A time form requires an explicitly written meter",
    )?;
    let meter = &index.measures()[measure.unwrap()].meter;
    let terms = meter.terms();
    let valid = match form {
        None => true,
        Some(TimeForm::Name(form)) => match form {
            schema::TimeFormName::Fraction => !terms.is_empty(),
            schema::TimeFormName::None => true,
            schema::TimeFormName::Common | schema::TimeFormName::Cut => {
                terms.len() == 1 && terms[0].numerators().len() == 1
            }
            schema::TimeFormName::SingleNumber
            | schema::TimeFormName::Note
            | schema::TimeFormName::DottedNote => terms.len() == 1,
        },
        Some(TimeForm::Text(row)) if terms.is_empty() => {
            (1..=64).contains(&row.text.chars().count())
        }
        Some(TimeForm::Symbol(row)) if terms.is_empty() => {
            (1..=64).contains(&row.symbol.chars().count())
        }
        Some(TimeForm::Interchangeable(row)) if !terms.is_empty() => {
            Meter::parse(&row.interchangeable)
                .ok()
                .is_some_and(|other| {
                    other != **meter && other.nominal_length() == meter.nominal_length()
                })
        }
        _ => false,
    };
    row.require(
        valid,
        INVALID_TIME_FORM,
        "form",
        "The printed form does not apply to the meter",
    )
}

fn harmony(row: &Row<'_>, document: &Document) -> Result<()> {
    let measure: usize = row.target_path.split('/').nth(3).unwrap().parse().unwrap();
    let directions = document.music.measures[measure]
        .directions
        .as_ref()
        .unwrap();
    let chord = ChordSymbol::parse(&directions.harmony.as_ref().unwrap()[ordinal(row)].value);
    for field in row.style.fields().filter(|&field| field != "of") {
        row.require(
            chord
                .as_ref()
                .is_some_and(|chord| chord.admits_style(field)),
            INAPPLICABLE_HARMONY_STYLE,
            field,
            "This style field does not apply to the chord symbol",
        )?;
    }
    Ok(())
}

fn span(
    row: &Row<'_>,
    style: &schema::SpanStyle,
    document: &Document,
    routes: &RouteModel,
    index: &Index,
) -> Result<()> {
    let kind = kind(row).expect("checked span kind");
    let spans = document.music.spans.as_ref().unwrap();
    let target = spans.record(kind, ordinal(row)).expect("indexed span");
    let text = target.text;
    row.require(
        kind != IndicationKind::Pedal,
        REF,
        "of",
        "Pedal appearance has its own table",
    )?;
    let line = kind == IndicationKind::Line;
    let labeled = matches!(
        kind,
        IndicationKind::Line
            | IndicationKind::Slide
            | IndicationKind::Glissando
            | IndicationKind::HammerOn
            | IndicationKind::PullOff
            | IndicationKind::OctaveLine
    );
    let flexible = matches!(
        kind,
        IndicationKind::Line
            | IndicationKind::Slur
            | IndicationKind::Hairpin
            | IndicationKind::Slide
            | IndicationKind::Glissando
            | IndicationKind::HammerOn
            | IndicationKind::PullOff
            | IndicationKind::VoiceLeading
    );
    row.fields(
        &["line_type", "dash_length", "space_length", "segments"],
        flexible,
    )?;
    row.fields(
        &["enclosure", "language", "font"],
        labeled
            && (text.is_some()
                || matches!(
                    kind,
                    IndicationKind::HammerOn | IndicationKind::PullOff | IndicationKind::OctaveLine
                )),
    )?;
    row.fields(
        &["placement"],
        !matches!(
            kind,
            IndicationKind::Arpeggio | IndicationKind::NonArpeggiate | IndicationKind::Tremolo
        ),
    )?;
    row.fields(&["unbroken"], kind == IndicationKind::Arpeggio)?;
    if let Some(spread) = &style.spread {
        let valid = line
            && text.is_some_and(|text| {
                PrintedText::spread(spread).is_ok_and(|pieces| pieces.concat() == text)
            });
        row.require(
            valid,
            INVALID_LINE_SPREAD,
            "spread",
            "Spread pieces must reproduce a line's text at valid cuts",
        )?;
    }
    segments(
        row,
        target.from,
        target.to,
        style.segments.as_deref(),
        routes,
        index,
        matches!(kind, IndicationKind::Line | IndicationKind::Hairpin),
    )
}

fn segments(
    row: &Row<'_>,
    from: &str,
    to: Option<&str>,
    segments: Option<&[Segment]>,
    routes: &RouteModel,
    index: &Index,
    cuts: bool,
) -> Result<()> {
    let Some(segments) = segments.filter(|rows| !rows.is_empty()) else {
        return Ok(());
    };
    let resolve = |text: &str| {
        if cuts {
            index.cut(text)
        } else {
            index.note_point(text)
        }
    };
    let (Some(from), Some(to)) = (resolve(from), to.and_then(resolve)) else {
        return Err(row.error(
            INVALID_SPAN_SEGMENT,
            "segments",
            "The span has no segmentable endpoints",
        ));
    };
    let mut distinct = BTreeSet::new();
    for (i, segment) in segments.iter().enumerate() {
        let valid = resolve(&segment.at).is_some_and(|at| {
            distinct.insert(at)
                && ((from < at && at < to)
                    || (from >= to
                        && routes.views(index).any(|view| {
                            // Points along the route: (visit, written position).
                            let visits = |at: WrittenPosition| {
                                view.route
                                    .occurrences_to(at.measure)
                                    .filter(move |&(_, visit)| visit.reaches_point(at))
                                    .map(move |(i, _)| (i, at))
                            };
                            visits(from)
                                .next()
                                .zip(visits(to).last())
                                .is_some_and(|(lo, hi)| visits(at).any(|mid| lo < mid && mid < hi))
                        })))
        });
        if !valid {
            return Err(Diagnostic::error(
                INVALID_SPAN_SEGMENT,
                &format!("{}/segments/{i}/at", row.at),
                "A print segment requires a distinct position inside its span",
            ));
        }
    }
    Ok(())
}
