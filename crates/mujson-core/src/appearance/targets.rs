use super::*;
use crate::harmony::ChordSymbol;
use crate::schema::{
    self, AppearanceRow::*, Clef, IndicationKind, Key, Segment, TimeForm, TimeSymbol, TimeText,
};
use crate::{message, tablature, time_signatures, Meter, Rational, WrittenPosition};

pub(super) fn check(
    row: &Row<'_>,
    routes: &RouteModel,
    input: &Inputs<'_>,
    index: &Index,
) -> Result<()> {
    let document = input.document;
    let measure = || index.measure_ordinal(row.of);
    let exists = |found| row.require(found, REF, "of", missing_object(row));
    match row.style {
        SpanStyle(style) => span(row, style, document, routes, index)?,
        SpanEndStyle(_) => {
            row.fields(
                &["line_end"],
                kind(row) == Some(IndicationKind::Line),
                "only a line has it",
            )?;
            row.require(
                matches!(
                    kind(row),
                    Some(IndicationKind::Line | IndicationKind::Pedal)
                ),
                REF,
                "of",
                format!(
                    "This row is for {}. Only the ends of a line or a pedal have a look of their own.",
                    row.object()
                ),
            )?;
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
                "only a soft pedal that is printed with its sign has a text",
            )?;
        }
        DisplayStaff(_) => {
            let movable = matches!(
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
            );
            let message = format!(
                "This row is for {}, which is always printed at the staff of its notes or its own \
                 \"staff\".",
                row.object()
            );
            row.require(movable, REF, "of", message)?;
        }
        RouteSignStyle(_) => {
            let printed =
                kind(row) == Some(IndicationKind::Jump) || route_text(row, document).is_some();
            let message = format!(
                "This row is for {}, which prints no text or sign.",
                row.object()
            );
            row.require(printed, REF, "of", message)?;
        }
        MarkStyle(style) => {
            exists(mark(row, document, index, style.mark).is_some())?;
            row.fields(
                &["with_natural"],
                style.mark == crate::schema::MarkKind::AccidentalMark,
                "only the mark \"accidental_mark\" has it",
            )?;
            row.fields(
                &["order"],
                !matches!(
                    style.mark,
                    schema::MarkKind::LetRing | schema::MarkKind::OtherArticulation
                ),
                "the marks \"let_ring\" and \"other_articulation\" have none",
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
                        .head_at(&row.target_path)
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
        TimeFormStyle(style) => time_form(row, input, style, measure())?,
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
                "\"print_bracket\" and \"print_label\" are both false, and an ending must show one of them.",
            )?;
        }
        HarmonyStyle(_) => harmony(row, document)?,
        OssiaStyle(style) => row.require(
            style.size != Some(schema::NotationSize::GraceCue),
            BAD,
            "size",
            "\"grace_cue\" is not a size for an ossia. It can be \"full\", \"cue\" or \"large\".",
        )?,
        StringStyle(_) => {
            let head = document.head_at(&row.target_path);
            exists(head.is_some_and(|head| head.string.is_some()))?;
            let message = "This note is on a tablature, where its line shows the string.";
            row.require(!on_tablature(row, input), REF, "of", message)?;
        }
        AccidentalStyle(_) => {
            let message = "This note is on a tablature, where no accidentals are printed.";
            row.require(!on_tablature(row, input), REF, "of", message)?;
        }
        NoteheadStyle(style) if on_tablature(row, input) => {
            const WHY: &str = "a note on a tablature is printed as its fret, or as a cross";
            use schema::NoteheadShape::{Normal, X};
            row.fields(&["smufl", "filled"], false, WHY)?;
            row.fields(&["shape"], matches!(style.shape, Some(Normal | X)), WHY)?;
        }
        PositionStyle(_) => row.require(
            crate::semantic::Head::named(index, row.of)
                .is_some_and(|head| head.head.pitch.is_none()),
            REF,
            "of",
            "A pitched note stands at the height of its pitch. \"position\" is for a rest or an \
             unpitched note.",
        )?,
        _ => {}
    }
    Ok(())
}

/// Whether the head of a row is printed as a fret and nothing else.
fn on_tablature(row: &Row<'_>, input: &Inputs<'_>) -> bool {
    crate::semantic::Head::named(input.index(), row.of)
        .and_then(|head| head.head.position.staff)
        .is_some_and(|staff| input.tablatures().own(staff).is_some())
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
    get(document.head_at(&row.target_path)?.marks).or_else(|| {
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
    input: &Inputs<'_>,
    style: &schema::TimeFormStyle,
    measure: Option<usize>,
) -> Result<()> {
    let shows = |scope: &&str| input.tablatures().shows_another(input.index().rank(scope));
    if let Some(scope) = style.scope.as_deref().filter(shows) {
        let message = tablature::without_time_signature(scope);
        return Err(row.error(INVALID_TABLATURE, "scope", message));
    }
    let written = &input.document.music.measures[measure.expect("a row for a measure")];
    let scopes = time_signatures::wider(input.document, input.index(), style.scope.as_deref());
    let Some(signature) = time_signatures::written(written, scopes) else {
        let scope = style.scope.as_deref().map_or_else(String::new, |scope| {
            format!(" for {}", message::quote(scope))
        });
        let message = format!(
            "Measure {} writes no time signature{scope}, so none is printed there.",
            message::quote(row.of)
        );
        return Err(row.error(INVALID_TIME_FORM, "of", message));
    };
    let meter = Meter::parse(signature.time).expect("checked meter");
    fits(row, style.form.as_ref(), &meter)?;
    let Some(grouping) = &style.grouping else {
        return Ok(());
    };
    let length = |meter: &Meter| meter.nominal_length();
    let groups = Meter::parse(grouping).expect("checked beat groups");
    let message = match length(&meter) {
        None => "Free time (\"senza_misura\") has no beats to group.".into(),
        Some(full) if length(&groups) != Some(full) => format!(
            "The beat groups {} last {}, and the time signature {meter} {}. They must fill it.",
            message::quote(grouping),
            message::quarters(length(&groups).expect("beat groups have a length")),
            message::quarters(full),
        ),
        Some(_) => return Ok(()),
    };
    Err(row.error(INVALID_METER_GROUPING, "grouping", message))
}

/// Whether a time signature can be printed in a form.
fn fits(row: &Row<'_>, form: Option<&TimeForm>, meter: &Meter) -> Result<()> {
    let terms = meter.terms();
    let one_lower = terms.len() == 1;
    let one_upper = one_lower && terms[0].numerators().len() == 1;
    use schema::TimeFormName::{
        Common, Cut, DottedNote, Fraction, None as Hidden, Note, SingleNumber,
    };
    let what = match form {
        None | Some(TimeForm::Name(Hidden)) => return Ok(()),
        Some(TimeForm::Name(Fraction)) if !terms.is_empty() => return Ok(()),
        Some(TimeForm::Name(Common | Cut)) if one_upper => return Ok(()),
        Some(TimeForm::Name(SingleNumber | Note | DottedNote)) if one_lower => return Ok(()),
        Some(TimeForm::Name(form)) => {
            let need = match form {
                Fraction => "a time signature with numbers",
                Common | Cut => "a time signature with one upper and one lower number",
                _ => "a time signature with one lower number",
            };
            format!("{} is for {need}", message::quote(form.as_str()))
        }
        Some(TimeForm::Text(TimeText { text }) | TimeForm::Symbol(TimeSymbol { symbol: text })) => {
            if terms.is_empty() && (1..=64).contains(&text.chars().count()) {
                return Ok(());
            }
            "a text or symbol is for \"senza_misura\" and has 1 to 64 characters".into()
        }
        Some(TimeForm::Interchangeable(row)) => {
            let other = Meter::parse(&row.interchangeable).ok();
            let same_length =
                |other: Meter| other != *meter && other.nominal_length() == meter.nominal_length();
            if !terms.is_empty() && other.is_some_and(same_length) {
                return Ok(());
            }
            format!(
                "the second one, {}, must be another one of the same length",
                message::quote(&row.interchangeable)
            )
        }
    };
    let message = {
        let meter = message::quote(&meter.to_string());
        format!("The time signature {meter} cannot be printed so: {what}.")
    };
    Err(row.error(INVALID_TIME_FORM, "form", message))
}

/// The message for a row whose address leads to nothing.
fn missing_object(row: &Row<'_>) -> String {
    let table = row.style.table();
    let keys = AppearanceRow::subkeys(table).iter();
    let keys = keys.zip(row.style.address().into_iter().skip(1));
    // The values are JSON.
    let keys = keys.filter(|(_, value)| value != "null");
    let keys = keys.map(|(key, value)| format!("{} {value}", message::quote(key)));
    let keys = message::join(keys, "and");
    let with = if keys.is_empty() {
        keys
    } else {
        format!(", with {keys}")
    };
    format!(
        "This row of {} is for {}{with}. The score has no such object.",
        message::quote(table),
        row.object()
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
            format!(
                "{} has no meaning for the chord {}, which has no such part.",
                message::quote(field),
                message::quote(&directions.harmony.as_ref().unwrap()[ordinal(row)].value)
            ),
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
        "This is a pedal. Its look is in the table \"pedal\".",
    )?;
    let line = kind == IndicationKind::Line;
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
        "a span of this kind has no line to choose",
    )?;
    // These have a label that follows from the sign.
    let labelled = matches!(
        kind,
        IndicationKind::HammerOn | IndicationKind::PullOff | IndicationKind::OctaveLine
    );
    row.fields(
        &["text"],
        labelled,
        "only an octave line, a hammer-on or a pull-off has it here",
    )?;
    row.fields(
        &["enclosure", "language", "font"],
        labelled || text.is_some(),
        "this span prints no text",
    )?;
    row.fields(
        &["placement"],
        !matches!(
            kind,
            IndicationKind::Arpeggio | IndicationKind::NonArpeggiate | IndicationKind::Tremolo
        ),
        "arpeggios and tremolos stand at their notes and on no side of the staff",
    )?;
    row.fields(
        &["unbroken"],
        kind == IndicationKind::Arpeggio,
        "only an arpeggio has it",
    )?;
    if let Some(spread) = &style.spread {
        let valid = line
            && text.is_some_and(|text| {
                PrintedText::spread(spread).is_ok_and(|pieces| pieces.concat() == text)
            });
        row.require(
            valid,
            INVALID_LINE_SPREAD,
            "spread",
            "The pieces of \"spread\" must join to the \"text\" of the line, each with something visible.",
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
            "This span ends at one place and has no way on which it could be continued.",
        ));
    };
    let mut distinct = BTreeMap::new();
    for (i, segment) in segments.iter().enumerate() {
        let error = |message| {
            let pointer = format!("{}/segments/{i}/at", row.at);
            Fault::new(INVALID_SPAN_SEGMENT, pointer, message)
        };
        let shown = message::quote(&segment.at);
        let inside = resolve(&segment.at).filter(|&at| {
            (from < at && at < to)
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
                    }))
        });
        let Some(at) = inside else {
            return Err(error(format!(
                "{shown} is not between the two ends of this span. Write {} between them.",
                if cuts {
                    "a measure and an offset"
                } else {
                    "a note"
                }
            )));
        };
        if let Some(first) = distinct.insert(at, i) {
            let first = format!("{}/segments/{first}/at", row.at);
            return Err(
                error(format!("Two segments of this span begin at {shown}."))
                    .with_related(first, "the first one is here"),
            );
        }
    }
    Ok(())
}
