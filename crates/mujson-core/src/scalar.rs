//! Scalar field grammar and the shared checks used in the record tables.
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::names::{self, target, Owner, RecordKind::*, Target};
use crate::path::{Path, Place};
use crate::printed_text::{self, PrintedText};
use crate::{message, text, Fault};
use serde_json::{Number, Value};
use std::fmt;
use std::str::FromStr;

pub(crate) const MEASURE: Target = target(&[Measure], INVALID_ANCHOR_POSITION);
pub(crate) const NOTE: Target = target(&[Note, GraceNote], INVALID_ANCHOR_EVENT);
pub(crate) const STAFF: Target = target(&[Staff, OssiaStaff], INVALID_STAFF_REFERENCE);
pub(crate) const INSTRUMENT: Target = target(&[Instrument], INVALID_INSTRUMENT);
pub(crate) const PART: Target = target(&[Part], INVALID_CONTEXT);
pub(crate) const SCOPE: Target = target(&[Part, Staff, OssiaStaff, Voice], INVALID_SCOPE);
pub(crate) const STAFF_SCOPE: Target = target(&[Part, Staff, OssiaStaff], INVALID_SCOPE);
pub(crate) const TIME_SCOPE: Target = target(&[Part, Staff], INVALID_SCOPE);

#[derive(Clone, Copy)]
pub(crate) enum Rule {
    Required(&'static str),
    Empty,
    Default(&'static str),
    Vocabulary(&'static str),
    OneOf(&'static str, &'static str),
    Int(i64, i64, &'static str),
    Count(usize, usize, &'static str),
    Ratio(bool, &'static str),
    Local(&'static str),
    Position(bool, &'static str),
    NotePoint(Target, bool),
    Range(&'static str),
    Times(&'static str),
    Ref(Target),
    SamePart(Target),
    RefList(Target),
    /// The entries of a list of names differ.
    Distinct(&'static str),
    Key,
    /// A pitch, `rest` or the name of an instrument. A rest is refused where none may stand.
    Note,
    /// A spelled concert pitch.
    PitchName,
    /// The name of an instrument, which must not read as another value of `note`.
    InstrumentId,
    MetronomeValue,
    Tuplet,
    Meter,
    /// Beat groups in the syntax of a time signature (presentation, Section 7).
    BeatGroups,
    Transpose,
    Bpm,
    Harmony,
    Dynamic,
    Rules,
    Metadata,
    Fingering,
    Plain(bool, &'static str),
    Print(bool, Auto, &'static str),
    /// The printed text of a syllable: printed text with the lyric elision
    /// (core, Section 13.1) as part of its canonical spelling.
    Syllable(&'static str),
    Color,
    Language(&'static str),
    /// The rules that give the value when the field is omitted, each for its own objects
    /// (core, Section 14.1).
    Derived(&'static [crate::DerivationRule]),
    /// The value of an omitted field is stated by the specification without a rule.
    Stated,
}

#[derive(Clone, Copy)]
pub(crate) enum Auto {
    Forbid,
    Allow,
    Omit,
}

impl Rule {
    pub(crate) fn apply(
        self,
        value: &mut Value,
        path: &Path,
        ctx: &mut Context<'_>,
    ) -> Result<bool> {
        use Rule::*;
        let error = |code, message: String| Fault::new(code, path, message);
        let string = value.as_str().unwrap_or_default();
        let written = || message::quote(string);
        let mut canonical = None;
        let mut notice = "equivalent_spelling";
        match self {
            Required(_) => {}
            Empty => {
                if value.as_array().is_some_and(Vec::is_empty)
                    || value.as_object().is_some_and(serde_json::Map::is_empty)
                {
                    ctx.notice(
                        "empty_collection",
                        path,
                        format_args!("{} is empty and can be left out.", message::field(path)),
                    );
                    return Ok(true);
                }
            }
            Default(expected) => {
                let matches = match &*value {
                    Value::String(value) => value == expected,
                    Value::Bool(value) => expected == if *value { "true" } else { "false" },
                    Value::Number(value) => expected
                        .parse::<i64>()
                        .ok()
                        .is_some_and(|default| value.as_i64() == Some(default)),
                    Value::Array(values) => {
                        expected == "[1]"
                            && matches!(values.as_slice(), [value] if value.as_u64() == Some(1))
                    }
                    _ => false,
                };
                if matches {
                    let shown = match &*value {
                        Value::String(value) => message::quote(value),
                        _ => expected.into(),
                    };
                    fixed_default(path, &shown, ctx);
                    return Ok(true);
                }
            }
            Vocabulary(_) => {}
            Derived(rules) => ctx.relative_default(path, rules),
            Stated => ctx.relative_default(path, &[]),
            OneOf(words, code) => {
                let words = words.split_ascii_whitespace();
                if !words.clone().any(|word| word == string) {
                    return Err(message::not_allowed(code, string, path, words));
                }
            }
            Int(low, high, code) => {
                if !value.as_i64().is_some_and(|n| (low..=high).contains(&n)) {
                    return Err(outside(code, path, value, low, high));
                }
            }
            Count(low, high, code) => {
                let length = value.as_array().map_or(0, Vec::len);
                if !(low..=high).contains(&length) {
                    return Err(error(code, wrong_count(path, length, low, high)));
                }
            }
            Ratio(positive, code) => {
                let ratio = string
                    .parse::<Rational>()
                    .map_err(|why| rational_error(INVALID_RATIONAL, path, string, why))?;
                if ratio < Rational::ZERO || (positive && ratio == Rational::ZERO) {
                    let message = format!(
                        "{} is {}. It must be {}.",
                        message::field(path),
                        written(),
                        if positive {
                            "greater than 0"
                        } else {
                            "0 or greater"
                        }
                    );
                    return Err(error(code, message));
                }
                notice = "rational_spelling";
                canonical = Some(ratio.to_string());
            }
            Local(code) => {
                let cut = string
                    .parse::<Cut>()
                    .map_err(|why| rational_error(code, path, string, why))?;
                notice = "rational_spelling";
                canonical = Some(cut.to_string());
            }
            Position(keep_zero, code) => {
                let (name, _) =
                    position(string).map_err(|why| position_error(code, path, string, why))?;
                ctx.reference(name, path, target(MEASURE.kinds, code), Owner::Any);
                ctx.cuts.push((path.to_string(), code, keep_zero));
            }
            NotePoint(target, allow_end) => {
                let (name, cut) = position(string)
                    .map_err(|why| position_error(target.code, path, string, why))?;
                match cut {
                    Cut::End if allow_end => {}
                    Cut::Offset(Rational::ZERO) => {
                        if string.contains('@') {
                            notice = "zero_position_offset";
                            canonical = Some(name.into());
                        }
                    }
                    _ => {
                        let start = message::quote(name);
                        let end = message::quote(&format!("{name}@end"));
                        let end = if allow_end {
                            format!(", or {end} for its end")
                        } else {
                            String::new()
                        };
                        let message = format!(
                            "{} is not a place at a note. Write {start} for its start{end}.",
                            written()
                        );
                        return Err(error(INVALID_ANCHOR_POSITION, message));
                    }
                }
                ctx.reference(name, path, target, Owner::Any);
            }
            Range(code) => {
                let ends = value.as_array().expect("range is an array");
                let ends = std::array::from_fn(|i| {
                    ends[i]
                        .as_str()
                        .expect("range endpoint is a string")
                        .to_owned()
                });
                let owner = path
                    .split()
                    .is_some_and(|(_, step)| step.text() == Some("of"));
                for end in &ends {
                    ctx.reference(end, path, target(MEASURE.kinds, code), Owner::Any);
                }
                ctx.ranges.push(names::RangeReference {
                    ends,
                    owner,
                    path: path.clone(),
                    code,
                });
            }
            Times(code) => {
                let items = value.as_array_mut().expect("times is an array");
                let mut times: Vec<_> = items.iter().map(|n| n.as_u64().unwrap_or(0)).collect();
                let ordered = times.is_sorted();
                times.sort_unstable();
                if times.is_empty() || times[0] == 0 || times.windows(2).any(|p| p[0] == p[1]) {
                    let message = match times.windows(2).find(|pair| pair[0] == pair[1]) {
                        _ if times.is_empty() => {
                            "The list of passes is empty. Write at least one, or leave the field out.".into()
                        }
                        _ if times[0] == 0 => "The list has pass 0. Passes are counted from 1.".into(),
                        pair => format!(
                            "Pass {} is in the list twice.",
                            pair.map_or(0, |pair| pair[0])
                        ),
                    };
                    return Err(error(code, message));
                }
                if !ordered {
                    ctx.notice(
                        "record_order",
                        path,
                        format_args!("The passes are not in ascending order."),
                    );
                    *items = times.into_iter().map(Value::from).collect();
                }
                return Ok(false);
            }
            Ref(target) => ctx.reference(string, path, target, Owner::Any),
            SamePart(target) => ctx.reference_in_part(string, path, target),
            RefList(target) => {
                for (i, name) in value.as_array().expect("reference list").iter().enumerate() {
                    ctx.reference(
                        name.as_str().expect("reference name"),
                        &path.entry(i),
                        target,
                        Owner::Any,
                    );
                }
            }
            Distinct(code) => {
                let mut seen = std::collections::BTreeMap::new();
                let names = value.as_array().expect("name list");
                for (i, name) in names.iter().filter_map(Value::as_str).enumerate() {
                    if let Some(first) = seen.insert(name, i) {
                        let message = format!("{} is in this list twice.", message::quote(name));
                        return Err(Fault::new(code, path.entry(i), message)
                            .with_related(path.entry(first), "first written here"));
                    }
                }
            }
            Key => {
                let mut steps = 0u8;
                for accidental in value.as_array().expect("key signature list") {
                    let accidental = accidental.as_str().unwrap_or_default();
                    let Some((step, _)) = pitch_class(accidental) else {
                        let message = format!(
                            "{} is not an accidental of a key signature. Write a step and its \
                             accidental, such as \"F#\" or \"Bb\".",
                            message::quote(accidental)
                        );
                        return Err(error(INVALID_CONTEXT, message));
                    };
                    if steps & (1 << step) != 0 {
                        let message = format!(
                            "The key signature has two accidentals for the step {}.",
                            &STEPS[step..=step]
                        );
                        return Err(error(INVALID_CONTEXT, message));
                    }
                    steps |= 1 << step;
                }
            }
            Note => match NoteKind::of(string) {
                NoteKind::Rest => {}
                NoteKind::Unpitched => ctx.reference_in_part(string, path, INSTRUMENT),
                NoteKind::Pitched => return PitchName.apply(value, path, ctx),
            },
            PitchName => {
                let pitch = Pitch::parse(string).filter(|pitch| pitch.valid_written());
                canonical = Some(pitch.map(Pitch::spelling).ok_or_else(|| {
                    let message = if NoteKind::of(string) == NoteKind::Pitched {
                        format!(
                            "The pitch {} is out of range. Pitches go from \"C-1\" to \"G9\".",
                            written()
                        )
                    } else {
                        format!("{} is not a pitch. Write one such as \"E4\".", written())
                    };
                    error(INVALID_PITCH_SPELLING, message)
                })?);
            }
            InstrumentId => {
                let what = match NoteKind::of(string) {
                    NoteKind::Rest => "a rest",
                    NoteKind::Pitched => "a pitch",
                    NoteKind::Unpitched => return Ok(false),
                };
                let message = format!(
                    "{} cannot be the name of an instrument: as a note it is {what}.",
                    written()
                );
                return Err(error(INVALID_ID, message));
            }
            MetronomeValue => {
                let name = string.trim_end_matches('.');
                let dots = string.len() - name.len();
                let valid = name
                    .parse::<WrittenValue>()
                    .is_ok_and(|value| value != WrittenValue::Measure);
                if !valid {
                    let measure = WrittenValue::Measure.as_str();
                    let words = WrittenValue::WORDS.iter().filter(|&&word| word != measure);
                    let error =
                        message::not_allowed(INVALID_NOTATED_DURATION, name, path, words.copied());
                    return Err(
                        error.with_advice(|_, _| " Dots may follow, such as \"4.\".".to_owned())
                    );
                }
                if dots > 8 {
                    let message =
                        format!("{} has {dots} dots. A note value has at most 8.", written());
                    return Err(error(INVALID_NOTATED_DURATION, message));
                }
            }
            Tuplet => {
                let (actual, normal) = string
                    .split_once(':')
                    .and_then(|(a, n)| Some((digits::<u8>(a)?, digits::<u8>(n)?)))
                    .filter(|(a, n)| (1..=64).contains(a) && (1..=64).contains(n))
                    .ok_or_else(|| {
                        let message = format!(
                            "{} is not the ratio of a tuplet. Write two numbers from 1 to 64, \
                             such as \"3:2\" for three in the time of two.",
                            written()
                        );
                        error(INVALID_TUPLET, message)
                    })?;
                canonical = Some(format!("{actual}:{normal}"));
            }
            Meter => {
                canonical = Some(
                    self::Meter::parse(string)
                        .map_err(|code| error(code, wrong_meter(string, code)))?
                        .to_string(),
                );
            }
            BeatGroups => {
                let groups = self::Meter::parse(string).ok();
                let groups = groups.filter(|groups| !groups.terms.is_empty());
                let groups = groups.ok_or_else(|| {
                    let message = format!(
                        "{} is not a list of beat groups. Write up to 16 groups and their unit as \
                         in a time signature, such as \"3+3+2/8\".",
                        written()
                    );
                    error(INVALID_METER_GROUPING, message)
                })?;
                canonical = Some(groups.to_string());
            }
            Transpose => {
                canonical = Some(transpose(string).ok_or_else(|| {
                    let message = format!(
                        "{} is not a transposition. Write a direction and an interval, \
                                 such as \"-M2\", \"+m3\" or \"-P8\".",
                        written()
                    );
                    error(INVALID_CONTEXT, message)
                })?);
            }
            Bpm => {
                let display = value.to_string();
                let original = ctx.source.numbers.get(path).copied().unwrap_or(&display);
                let number = bpm(original).map_err(|capacity| {
                    let shown: String = original.chars().take(40).collect();
                    if capacity {
                        let message = format!(
                            "The tempo {shown} is beyond the range that this program can hold."
                        );
                        error(RESOURCE_LIMIT, message)
                    } else if value.as_f64().is_some_and(|value| value > 0.0) {
                        let message = format!(
                            "The tempo {shown} has more digits than a 64-bit floating-point number \
                             keeps. Write fewer digits."
                        );
                        error(INVALID_SCORE_TEMPO_POINT, message)
                    } else {
                        let message = format!("The tempo is {shown}. It must be greater than 0.");
                        error(INVALID_SCORE_TEMPO_POINT, message)
                    }
                })?;
                let spelling = number_spelling(&number);
                if spelling != original {
                    ctx.notice(
                        "equivalent_spelling",
                        path,
                        format_args!(
                            "The number is written {}. The canonical form writes {spelling}.",
                            message::quote(original)
                        ),
                    );
                }
                *value = Value::Number(number);
                return Ok(false);
            }
            Dynamic => {
                if printed_text::dynamic_glyphs(string).is_none() {
                    let words = printed_text::dynamic_symbols()
                        .iter()
                        .map(|(word, _)| *word);
                    return Err(message::not_allowed(INVALID_DIRECTION, string, path, words));
                }
            }
            Harmony => {
                canonical = Some(
                    crate::harmony::ChordSymbol::parse(string)
                        .ok_or_else(|| {
                            let message = format!(
                                "{} is not a chord symbol of the format. Write a root, a quality, \
                                 changes in parentheses and a bass, such as \"C\", \"F#m7\" or \
                                 \"Bb7(b9)/D\"; or \"N.C.\" for no chord.",
                                written()
                            );
                            error(INVALID_DIRECTION, message)
                        })?
                        .to_string(),
                );
            }
            Rules => {
                if !valid_rules(string) {
                    let message = format!(
                        "{} is not the name of a rule set. Write \"standard/1\", \"unspecified\", \
                         or a reversed domain name and a version, such as \"com.example/1\".",
                        written()
                    );
                    return Err(error(INVALID_DERIVATION_RULES, message));
                }
                if !matches!(string, "standard/1" | "unspecified") {
                    ctx.notice(
                        "unknown_derivation_rules",
                        path,
                        format_args!(
                            "This program does not know the rule set {}. It takes omitted values \
                             from the rules of \"standard/1\", which may not be what the author meant.",
                            message::quote(string)
                        ),
                    );
                }
            }
            Fingering => {
                if string.len() > 4096
                    || !string.split(' ').all(|entry| {
                        entry
                            .split('-')
                            .all(|digit| matches!(digit.as_bytes(), [b'0'..=b'5']))
                    })
                {
                    let message = format!(
                        "{} is not a fingering. Write fingers from 0 to 5, a hyphen for a change \
                         of finger and one space between fingers, such as \"1\" or \"2-3 5\".",
                        written()
                    );
                    return Err(error(INVALID_FINGERING, message));
                }
            }
            Metadata => {
                if string.len() > 4 * 1024 * 1024 {
                    let message = format!(
                        "This text is {} bytes long. At most 4194304 (4 MiB) are allowed.",
                        string.len()
                    );
                    return Err(error(INVALID_SCORE_METADATA, message));
                }
                if !string.chars().all(text::xml_character) {
                    let message = "This text contains a character that cannot stand in XML, such \
                                   as a control character. Remove it."
                        .into();
                    return Err(error(INVALID_SCORE_METADATA, message));
                }
            }
            Plain(allow_empty, code) => {
                if (!allow_empty || !string.is_empty()) && text::blank(string)
                    || !string
                        .chars()
                        .all(|c| text::xml_character(c) && !printed_text::is_private_use(c))
                {
                    let message = if text::blank(string) {
                        format!(
                            "The text {} shows nothing. Write at least one visible character.",
                            written()
                        )
                    } else {
                        format!("The text {} contains a control character or one for private use. Remove it.", written())
                    };
                    return Err(error(code, message));
                }
                notice = "text_blanks";
                canonical = Some(string.trim().replace("\r\n", "\n").replace('\r', "\n"));
            }
            Print(..) | Syllable(_) => {
                let (allow_empty, auto, code) = match self {
                    Print(allow_empty, auto, code) => (allow_empty, auto, code),
                    Syllable(code) => (false, Auto::Forbid, code),
                    _ => unreachable!("printed text rule"),
                };
                let fail = |why: printed_text::PrintedTextError| {
                    let code = if why.code == INVALID_PRINTED_TEXT {
                        code
                    } else {
                        why.code
                    };
                    let error = Fault::new(code, path, why.explain(string));
                    match why.unknown_glyph(string).map(str::to_owned) {
                        Some(name) => error.with_advice(move |_, search| {
                            printed_text::similar_glyph(&name, search)
                                .map_or_else(String::new, message::hint)
                        }),
                        None => error,
                    }
                };
                let mut printed = PrintedText::parse_unbounded(string).map_err(fail)?;
                notice = "text_blanks";
                if matches!(self, Syllable(_)) {
                    let lyric = printed.clone().canonical_lyric();
                    if lyric != printed {
                        notice = "equivalent_spelling";
                        printed = lyric;
                    }
                }
                // The one length check, on the canonical spelling (canonical, Section 2.6).
                printed.check_size(string).map_err(fail)?;
                if printed.is_empty() && !allow_empty {
                    let message =
                        "The printed text is empty. Write at least one visible character.".into();
                    return Err(error(code, message));
                }
                if printed.has_auto() && matches!(auto, Auto::Forbid) {
                    let why = format!("{} has none", message::place(path));
                    return Err(no_default_text(path, &why));
                }
                if printed.is_auto() && matches!(auto, Auto::Omit) {
                    default_text(path, ctx);
                    return Ok(true);
                }
                canonical = Some(printed.to_string());
            }
            Color => {
                canonical = Some(color(string).ok_or_else(|| {
                    let message = format!(
                        "{} is not a colour that can be seen. Write \"#RRGGBB\", or \"#AARRGGBB\" \
                         with an opacity AA above 00, such as \"#FF0000\" for red.",
                        written()
                    );
                    error(INVALID_APPEARANCE_PROPERTIES, message)
                })?);
            }
            Language(code) => {
                if !language(string) {
                    let message = format!(
                        "{} is not a language tag. Write one of BCP 47, such as \"en\", \"de\" or \
                         \"zh-Hans\".",
                        written()
                    );
                    return Err(error(code, message));
                }
            }
        }
        if let Some(canonical) = canonical.filter(|canonical| canonical != string) {
            spelling_notice(notice, path, string, &canonical, ctx);
            *value = Value::String(canonical);
        }
        Ok(false)
    }
}

/// The error of `${auto}` where there is no default text.
pub(crate) fn no_default_text(path: impl Into<Place>, why: &str) -> Fault {
    let message =
        format!("\"${{auto}}\" stands for the default text, and {why}. Write the text itself.");
    Fault::new(PRINTED_TEXT_AUTO_UNAVAILABLE, path, message)
}

/// The notice of a text that is nothing but `${auto}`.
pub(crate) fn default_text(path: impl Into<Place>, ctx: &mut Context<'_>) {
    ctx.notice(
        "equivalent_spelling",
        path,
        format_args!("The text \"${{auto}}\" alone is the default. It can be left out."),
    );
}

/// Another spelling than the canonical one, which this function names.
pub(crate) fn spelling_notice(
    kind: &'static str,
    path: impl Into<Place>,
    written: &str,
    canonical: &str,
    ctx: &mut Context<'_>,
) {
    let (written, spelling) = (message::quote(written), message::quote(canonical));
    if written == spelling {
        // The two differ after the part that is shown.
        ctx.notice(
            kind,
            path,
            format_args!("The canonical form writes the text {written} in another way."),
        );
    } else {
        ctx.notice(
            kind,
            path,
            format_args!("This is written {written}. The canonical form writes {spelling}."),
        );
    }
}

/// A value that the omitted field has too. `default` is as in the record tables, without quotes.
pub(crate) fn fixed_default(path: impl Into<Place>, default: &str, ctx: &mut Context<'_>) {
    let path = path.into();
    let field = message::field(path.clone());
    ctx.notice(
        "fixed_default",
        path,
        format_args!(
            "{field} is {default}, the value it has without being written. It can be left out."
        ),
    );
}

/// A word outside the vocabulary of a field.
pub(crate) fn not_allowed(
    code: &'static str,
    path: &Path,
    value: &Value,
    words: &'static [&'static str],
) -> Fault {
    let written = value.as_str().unwrap_or_default();
    message::not_allowed(code, written, path, words.iter().copied())
}

/// A number outside the range of a field.
pub(crate) fn outside(
    code: &'static str,
    path: &Path,
    value: &Value,
    low: i64,
    high: i64,
) -> Fault {
    let expected = format!("a whole number{}", crate::decode::range(low, high));
    let error = crate::decode::wrong_type(path, value, &expected);
    Fault::new(code, path, error.message)
}

fn wrong_count(path: &Path, length: usize, low: usize, high: usize) -> String {
    let field = message::field(path);
    let found = message::count(length, "entry", "entries");
    let expected = if high == usize::MAX {
        format!("at least {low}")
    } else if low == high {
        format!("exactly {low}")
    } else if low == 0 {
        format!("at most {high}")
    } else {
        format!("{low} to {high}")
    };
    format!("{field} has {found}. It must have {expected}.")
}

fn wrong_meter(written: &str, code: &'static str) -> String {
    let shown = message::quote(written);
    match code {
        UNSUPPORTED_ALTERNATING_TIME => format!(
            "{shown} has several time signatures. A measure has one; write \"time\" at each \
             measure where it changes."
        ),
        INVALID_METER_BEAT_UNIT => {
            format!("The lower number of the time signature {shown} must be from 1 to 1024.")
        }
        UNSUPPORTED_IRRATIONAL_METER => format!(
            "The lower number of the time signature {shown} is not a power of two. It must be 1, \
             2, 4, 8 and so on, up to 1024."
        ),
        INVALID_METER_BEATS => format!(
            "The number of beats of the time signature {shown} is out of range. It must be from 1 \
             to 1024."
        ),
        INVALID_METER_GROUPING => format!(
            "The time signature {shown} is too large. It can have up to 16 groups and 1024 beats \
             of its smallest unit."
        ),
        _ => format!(
            "{shown} is not a time signature. Write beats and beat unit, such as \"4/4\" or \
             \"3+2/8\", or \"senza_misura\"."
        ),
    }
}

/// A number inside a string: ASCII decimal digits without a sign (core,
/// Section 3.4). `None` when it is not one, or beyond `T`.
fn digits<T: FromStr>(text: &str) -> Option<T> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

/// An exact rational number in lowest terms, used for musical time in quarter notes.
///
/// Written in the file as `"n"` or `"n/d"`. The format does not bound musical
/// time; this type holds numerators of `i64` and denominators of `u32`, and an
/// operation beyond them (or a division by zero) returns an error instead of a
/// wrong value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Rational {
    numerator: i64,
    denominator: u32,
}

impl Rational {
    /// Zero.
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    /// One.
    pub const ONE: Self = Self {
        numerator: 1,
        denominator: 1,
    };

    /// The reduced value of `numerator / denominator`.
    ///
    /// # Errors
    ///
    /// Fails when the denominator is zero.
    pub fn new(numerator: i64, denominator: u32) -> std::result::Result<Self, &'static str> {
        Self::reduced(numerator.into(), u64::from(denominator))
    }

    pub(crate) fn floor(self) -> i64 {
        self.numerator.div_euclid(i64::from(self.denominator))
    }

    /// The integer value when the denominator is one.
    pub fn whole(self) -> Option<i64> {
        (self.denominator == 1).then_some(self.numerator)
    }

    /// The sum, or an error on overflow.
    pub fn checked_add(self, right: Self) -> std::result::Result<Self, &'static str> {
        let (a, b) = (i128::from(self.numerator), u64::from(self.denominator));
        let (c, d) = (i128::from(right.numerator), u64::from(right.denominator));
        Self::reduced(a * i128::from(d) + c * i128::from(b), b * d)
    }

    /// The difference, or an error on overflow.
    pub fn checked_sub(self, right: Self) -> std::result::Result<Self, &'static str> {
        let (a, b) = (i128::from(self.numerator), u64::from(self.denominator));
        let (c, d) = (i128::from(right.numerator), u64::from(right.denominator));
        Self::reduced(a * i128::from(d) - c * i128::from(b), b * d)
    }

    /// The product, or an error on overflow.
    pub fn checked_mul(self, right: Self) -> std::result::Result<Self, &'static str> {
        Self::reduced(
            i128::from(self.numerator) * i128::from(right.numerator),
            u64::from(self.denominator) * u64::from(right.denominator),
        )
    }

    /// The quotient, or an error on overflow or division by zero.
    pub fn checked_div(self, right: Self) -> std::result::Result<Self, &'static str> {
        let numerator = i128::from(self.numerator) * i128::from(right.denominator);
        let denominator = u128::from(self.denominator) * u128::from(right.numerator.unsigned_abs());
        Self::reduced_wide(
            if right.numerator < 0 {
                -numerator
            } else {
                numerator
            },
            denominator,
        )
    }

    fn reduced(numerator: i128, denominator: u64) -> std::result::Result<Self, &'static str> {
        Self::reduced_wide(numerator, denominator.into())
    }

    fn reduced_wide(numerator: i128, denominator: u128) -> std::result::Result<Self, &'static str> {
        if denominator == 0 {
            return Err(DIVISION_BY_ZERO);
        }
        let mut a = numerator.unsigned_abs();
        let mut b = denominator;
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Ok(Self {
            numerator: i64::try_from(numerator / a as i128).map_err(|_| NUMERATOR_CAPACITY)?,
            denominator: u32::try_from(denominator / a).map_err(|_| DENOMINATOR_CAPACITY)?,
        })
    }
}

impl Default for Rational {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (i128::from(self.numerator) * i128::from(other.denominator))
            .cmp(&(i128::from(other.numerator) * i128::from(self.denominator)))
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The errors of a rational that is well-formed and beyond this implementation.
const NUMERAL_CAPACITY: &str = "A numeral of the rational exceeds the capacity of this reader";
const NUMERATOR_CAPACITY: &str = "Rational numerator exceeds the capacity of this reader";
const DENOMINATOR_CAPACITY: &str = "Rational denominator exceeds the capacity of this reader";

fn beyond_capacity(why: &str) -> bool {
    [NUMERAL_CAPACITY, NUMERATOR_CAPACITY, DENOMINATOR_CAPACITY].contains(&why)
}

const DIVISION_BY_ZERO: &str = "Rational denominator is zero";
const NEGATIVE_CUT: &str = "Cut must be nonnegative";
const UNNAMED_POSITION: &str = "Position requires an unambiguous measure name";

/// Refuse a rational or a cut with `code`, or as a capacity finding.
pub(crate) fn rational_error(
    code: &'static str,
    path: impl Into<Place>,
    written: &str,
    why: &'static str,
) -> Fault {
    let shown = message::quote(written);
    if beyond_capacity(why) {
        let message = format!(
            "The time {shown} is beyond the range that this program can hold: up to {} above and \
             {} below the line.",
            i64::MAX,
            u32::MAX
        );
        return Fault::new(RESOURCE_LIMIT, path, message);
    }
    let message = match why {
        DIVISION_BY_ZERO => format!("The time {shown} divides by zero."),
        NEGATIVE_CUT => {
            format!(
                "The offset {shown} is before the start of the measure. It must be 0 or greater."
            )
        }
        UNNAMED_POSITION => {
            let name = written.split_once('@').map_or(written, |(name, _)| name);
            let why = names::fault(name).filter(|_| !name.is_empty());
            let why = why.unwrap_or_else(|| format!("{shown} does not begin with a name."));
            format!(
                "{why} Write the name of a record, with an offset after \"@\" where one is meant."
            )
        }
        _ => format!(
            "{shown} is not a time. Write quarter notes as a whole number or a fraction, such as \
             \"2\" or \"3/2\"."
        ),
    };
    Fault::new(code, path, message)
}

/// The same for a position, whose offset stands after `@`.
pub(crate) fn position_error(
    code: &'static str,
    path: impl Into<Place>,
    written: &str,
    why: &'static str,
) -> Fault {
    match written.split_once('@') {
        Some((_, "")) if why != UNNAMED_POSITION => {
            let message = format!(
                "{} has nothing after \"@\". Write an offset, such as \"3/2\", or \"end\" there.",
                message::quote(written)
            );
            Fault::new(code, path, message)
        }
        Some((_, cut)) if why != UNNAMED_POSITION => rational_error(code, path, cut, why),
        _ => rational_error(code, path, written, why),
    }
}

impl FromStr for Rational {
    type Err = &'static str;
    fn from_str(source: &str) -> std::result::Result<Self, Self::Err> {
        let numeral = |text: &str, invalid: &'static str| {
            let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid);
            }
            let magnitude = digits.parse::<i128>().map_err(|_| NUMERAL_CAPACITY)?;
            Ok(if text.starts_with('-') {
                -magnitude
            } else {
                magnitude
            })
        };
        let (num, den) = source.split_once('/').unwrap_or((source, "1"));
        let num = numeral(num, "Invalid rational numerator")?;
        let den = numeral(den, "Invalid rational denominator")?;
        let numerator = if den < 0 { -num } else { num };
        Self::reduced_wide(numerator, den.unsigned_abs())
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.numerator)?;
        if self.denominator != 1 {
            write!(f, "/{}", self.denominator)?;
        }
        Ok(())
    }
}

/// The part of a position after `@`: an offset in the measure or its end.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Cut {
    /// A non-negative offset in quarter notes from the start of the measure.
    Offset(Rational),
    /// `end`: the end of the measure.
    End,
}

impl FromStr for Cut {
    type Err = &'static str;
    fn from_str(source: &str) -> std::result::Result<Self, Self::Err> {
        if source == "end" {
            return Ok(Self::End);
        }
        let offset: Rational = source.parse()?;
        if offset < Rational::ZERO {
            return Err(NEGATIVE_CUT);
        }
        Ok(Self::Offset(offset))
    }
}

impl fmt::Display for Cut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offset(offset) => offset.fmt(f),
            Self::End => f.write_str("end"),
        }
    }
}

pub(crate) fn position(source: &str) -> std::result::Result<(&str, Cut), &'static str> {
    let (name, cut) = source.split_once('@').unwrap_or((source, "0"));
    if !names::valid(name) {
        return Err(UNNAMED_POSITION);
    }
    Ok((name, cut.parse()?))
}

use crate::schema::WrittenValue;

pub(crate) fn beam_levels(value: WrittenValue) -> u32 {
    (value as u32).saturating_sub(WrittenValue::Quarter as u32)
}

/// How many beam levels a written value can carry.
pub fn written_value_beam_levels(name: &str) -> Option<u32> {
    let value = name.parse().ok()?;
    (value != WrittenValue::Measure).then(|| beam_levels(value))
}

pub(crate) fn written_duration(value: WrittenValue, dots: u8) -> Rational {
    dotted_duration(value as usize, dots)
}

/// The unscaled duration of a written value, in quarter-note units.
pub fn written_value_duration(name: &str, dots: u8) -> Option<Rational> {
    let value = name.parse().ok()?;
    (value != WrittenValue::Measure && dots <= 8).then(|| written_duration(value, dots))
}

fn dotted_duration(index: usize, dots: u8) -> Rational {
    Rational::new(32 * ((2 << dots) - 1), 1 << (index + usize::from(dots)))
        .expect("written duration")
}

pub(crate) fn is_written_duration(value: Rational) -> bool {
    // All undotted values are powers of two. Dots add consecutive halves.
    (0..WrittenValue::Measure as usize)
        .any(|index| (0..=8).any(|dots| dotted_duration(index, dots) == value))
}

const STEPS: &str = "CDEFGAB";

/// What the `note` field of a note record denotes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum NoteKind {
    /// A spelled pitch such as `"C#4"`.
    Pitched,
    /// `"rest"`.
    Rest,
    /// The name of an unpitched instrument.
    Unpitched,
}

impl NoteKind {
    /// Classify the value of a `note` field. What has the form of a pitch is one, also out of range.
    pub fn of(note: &str) -> Self {
        let is_pitch = || {
            let split = note.find(|c: char| c.is_ascii_digit() || c == '-')?;
            let (class, octave) = note.split_at(split);
            pitch_class(class)?;
            let digits = octave.strip_prefix('-').unwrap_or(octave);
            Some(!digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()))
        };
        match note {
            "rest" => Self::Rest,
            _ if is_pitch() == Some(true) => Self::Pitched,
            _ => Self::Unpitched,
        }
    }

    pub(crate) fn record_kind(self, grace: bool) -> crate::RecordKind {
        use crate::RecordKind;
        match self {
            Self::Rest => RecordKind::Rest,
            _ if grace => RecordKind::GraceNote,
            _ => RecordKind::Note,
        }
    }
}

const ALTERATIONS: [&str; 5] = ["bb", "b", "", "#", "##"];

/// Canonical spelling of an alteration from double flat to double sharp.
pub fn accidental_spelling(alteration: i32) -> Option<&'static str> {
    ALTERATIONS
        .get(usize::try_from(alteration.checked_add(2)?).ok()?)
        .copied()
}

/// Whether a string identifies one of the seven natural pitch steps.
pub fn is_pitch_step(step: &str) -> bool {
    step.len() == 1 && STEPS.contains(step)
}

pub(crate) fn pitch_class(name: &str) -> Option<(usize, i32)> {
    let (letter, accidental) = name.split_at_checked(1)?;
    let step = STEPS.find(letter)?;
    let alter = ALTERATIONS
        .iter()
        .position(|&spelling| spelling == accidental)? as i32
        - 2;
    Some((step, alter))
}

/// A spelled pitch, ordered by diatonic position and then by alteration.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Pitch {
    pub(crate) diatonic: i16,
    pub(crate) alter: i32,
}

impl Pitch {
    /// Parse the spelling. The written MIDI range is checked separately.
    pub fn parse(name: &str) -> Option<Self> {
        let split = name.find(|c: char| c.is_ascii_digit() || c == '-')?;
        let (class, octave) = name.split_at(split);
        let (step, alter) = pitch_class(class)?;
        let below = octave.strip_prefix('-');
        let number = digits::<i16>(below.unwrap_or(octave))?;
        let diatonic = if below.is_some() { -number } else { number }
            .checked_mul(7)?
            .checked_add(step as i16)?;
        Some(Self { diatonic, alter })
    }

    /// The natural pitch at a position of a staff whose lowest line is E4 (core, Section 7.2).
    pub fn at_position(position: i8) -> Self {
        Self {
            diatonic: 30 + i16::from(position),
            alter: 0,
        }
    }

    /// Diatonic steps from C0 (C0 is 0, D0 is 1, C1 is 7).
    pub fn diatonic(self) -> i16 {
        self.diatonic
    }

    /// Chromatic alteration in semitones (-2 double flat to +2 double sharp).
    pub fn alteration(self) -> i32 {
        self.alter
    }

    pub(crate) fn step(self) -> usize {
        self.diatonic.rem_euclid(7) as usize
    }

    /// The step letter, `"C"` to `"B"`.
    pub fn letter(self) -> &'static str {
        &STEPS[self.step()..self.step() + 1]
    }

    /// The octave number; C4 is middle C.
    pub fn octave(self) -> i16 {
        self.diatonic.div_euclid(7)
    }

    pub(crate) fn natural_semitones(diatonic: i16) -> i32 {
        const NATURAL: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        NATURAL[diatonic.rem_euclid(7) as usize] + i32::from(diatonic.div_euclid(7)) * 12
    }

    /// The MIDI number, which can fall outside the supported range.
    pub fn midi(self) -> i32 {
        Self::natural_semitones(self.diatonic) + 12 + self.alter
    }

    /// Transpose by the given signed diatonic steps and semitones.
    pub fn transpose(self, diatonic: i16, chromatic: i16) -> Option<Self> {
        let diatonic = self.diatonic.checked_add(diatonic)?;
        let midi = self.midi().checked_add(i32::from(chromatic))?;
        let alter = midi.checked_sub(Self::natural_semitones(diatonic) + 12)?;
        Some(Self { diatonic, alter })
    }

    pub(crate) fn written(self, transposition: &crate::Transposition) -> Self {
        self.transpose(-transposition.diatonic, -transposition.chromatic)
            .expect("checked transposition")
    }

    pub(crate) fn valid_written(self) -> bool {
        (-2..=2).contains(&self.alter) && (0..=127).contains(&self.midi())
    }

    pub(crate) fn spelling(self) -> String {
        let accidental = accidental_spelling(self.alter).expect("checked pitch spelling");
        format!("{}{accidental}{}", self.letter(), self.octave())
    }
}

/// Select the lowest spelling, keeping the earliest written head on a tie.
pub fn representative_head(pitches: impl IntoIterator<Item = Option<Pitch>>) -> Option<usize> {
    pitches
        .into_iter()
        .enumerate()
        .min_by_key(|(_, pitch)| *pitch)
        .map(|(i, _)| i)
}

/// A parsed time signature (`time` of a measure), such as `"6/8"`, `"3+2/8"` or
/// `"senza_misura"`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Meter {
    pub(crate) terms: Vec<MeterTerm>,
}

/// One `+`-separated term of a time signature: beat counts over one beat unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeterTerm {
    pub(crate) numerators: Vec<u16>,
    pub(crate) denominator: u16,
}

impl MeterTerm {
    pub(crate) fn lengths(&self) -> impl Iterator<Item = Rational> + '_ {
        self.numerators.iter().map(|&beats| {
            Rational::new(4 * i64::from(beats), self.denominator.into()).expect("bounded meter")
        })
    }

    /// The beat counts, for example `[3, 2]` for `3+2/8`.
    pub fn numerators(&self) -> &[u16] {
        &self.numerators
    }

    /// The beat unit, a power of two.
    pub fn denominator(&self) -> u16 {
        self.denominator
    }
}

impl Meter {
    /// An empty list denotes senza misura.
    pub fn terms(&self) -> &[MeterTerm] {
        &self.terms
    }

    /// The largest beat unit among the terms; `None` for senza misura.
    pub fn finest_unit(&self) -> Option<u16> {
        self.terms.iter().map(|term| term.denominator).max()
    }

    /// The measure length the signature implies, in quarter notes; `None` for senza misura.
    pub fn nominal_length(&self) -> Option<Rational> {
        let finest = self.finest_unit()?;
        let beats: i64 = self
            .terms
            .iter()
            .map(|term| {
                let beats = term.numerators.iter().copied().map(i64::from).sum::<i64>();
                beats * i64::from(finest / term.denominator)
            })
            .sum();
        Some(Rational::new(4 * beats, finest.into()).expect("bounded meter"))
    }

    /// Each beat group's duration and whether it uses the quarter grid for shorter notes.
    pub(crate) fn beat_groups(&self) -> impl Iterator<Item = (Rational, bool)> + '_ {
        self.terms.iter().flat_map(|term| {
            let quarter_grid = term.denominator <= 4;
            term.lengths().map(move |length| (length, quarter_grid))
        })
    }

    /// Parse a time signature as written in the file.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic code that refuses the value.
    pub fn parse(source: &str) -> std::result::Result<Self, &'static str> {
        if source == "senza_misura" {
            return Ok(Self { terms: Vec::new() });
        }
        if source.contains('|') || source.split_ascii_whitespace().count() > 1 {
            return Err(UNSUPPORTED_ALTERNATING_TIME);
        }
        let mut numerators = Vec::new();
        let mut terms = Vec::new();
        let mut count = 0;
        for term in source.split('+') {
            if let Some((beats, unit)) = term.split_once('/') {
                let unit: u16 = digits(unit).ok_or(INVALID_TIME_SIGNATURE)?;
                if !(1..=1024).contains(&unit) {
                    return Err(INVALID_METER_BEAT_UNIT);
                }
                if !unit.is_power_of_two() {
                    return Err(UNSUPPORTED_IRRATIONAL_METER);
                }
                numerators.push(digits(beats).ok_or(INVALID_TIME_SIGNATURE)?);
                if numerators.contains(&0) {
                    return Err(INVALID_METER_BEATS);
                }
                count += numerators.len();
                terms.push(MeterTerm {
                    numerators: std::mem::take(&mut numerators),
                    denominator: unit,
                });
            } else {
                numerators.push(digits(term).ok_or(INVALID_TIME_SIGNATURE)?);
            }
        }
        let meter = Self { terms };
        let finest = meter.finest_unit().ok_or(INVALID_TIME_SIGNATURE)?;
        let total: u64 = meter
            .terms
            .iter()
            .map(|term| {
                term.numerators
                    .iter()
                    .map(|&beats| u64::from(beats) * u64::from(finest / term.denominator))
                    .sum::<u64>()
            })
            .sum();
        if !numerators.is_empty() {
            return Err(INVALID_TIME_SIGNATURE);
        }
        if count > 16 || total > 1024 {
            return Err(if count == 1 {
                INVALID_METER_BEATS
            } else {
                INVALID_METER_GROUPING
            });
        }
        Ok(meter)
    }
}

impl fmt::Display for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.terms.is_empty() {
            return f.write_str("senza_misura");
        }
        for (index, term) in self.terms.iter().enumerate() {
            for (group, beats) in term.numerators.iter().enumerate() {
                if index + group > 0 {
                    f.write_str("+")?;
                }
                write!(f, "{beats}")?;
            }
            write!(f, "/{}", term.denominator)?;
        }
        Ok(())
    }
}

/// The canonical spelling: a degree without leading zeros, and one unison.
fn transpose(source: &str) -> Option<String> {
    if transpose_steps(source)? == (0, 0) {
        return Some("+P1".into());
    }
    let (interval, degree) = source.split_at(source.find(|c: char| c.is_ascii_digit())?);
    Some(format!("{interval}{}", degree.trim_start_matches('0')))
}

pub(crate) fn transpose_steps(source: &str) -> Option<(i16, i16)> {
    let suffix = source.strip_prefix(['+', '-'])?;
    let first_digit = suffix.find(|c: char| c.is_ascii_digit())?;
    let (quality, degree) = suffix.split_at(first_digit);
    let degree: i16 = digits(degree)?;
    if !(1..=71).contains(&degree) {
        return None;
    }
    let steps = degree - 1;
    let class = steps % 7;
    let perfect = matches!(class, 0 | 3 | 4);
    let adjustment = match quality {
        "P" if perfect => 0,
        "M" if !perfect => 0,
        "m" if !perfect => -1,
        _ if !quality.is_empty() && quality.len() <= 120 && quality.bytes().all(|c| c == b'A') => {
            quality.len() as i16
        }
        _ if !quality.is_empty() && quality.len() <= 120 && quality.bytes().all(|c| c == b'd') => {
            -(quality.len() as i16) - i16::from(!perfect)
        }
        _ => return None,
    };
    let semitones = Pitch::natural_semitones(steps) as i16 + adjustment;
    let sign = if source.starts_with('-') { -1 } else { 1 };
    Some((steps * sign, semitones * sign))
}

// Compare decimal values before admitting the binary64 wire representation.
// `Err(true)` is a value beyond the capacity of the exact rational type,
// `Err(false)` a spelling the format refuses.
fn bpm(source: &str) -> std::result::Result<Number, bool> {
    // The exact decimal value: `Err(false)` for a malformed or non-positive
    // number, `Err(true)` for one beyond the rational capacity.
    fn decimal(source: &str) -> std::result::Result<String, bool> {
        let (mantissa, exponent) = source.split_once(['e', 'E']).unwrap_or((source, "0"));
        let exponent = exponent.parse::<i32>().map_err(|_| true)?;
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits = format!("{whole}{fraction}");
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(false);
        }
        let significant = digits.trim_start_matches('0');
        if significant.is_empty() {
            return Err(false);
        }
        let decimal = i32::try_from(whole.len())
            .ok()
            .and_then(|n| n.checked_add(exponent))
            .and_then(|n| n.checked_sub(i32::try_from(digits.len() - significant.len()).ok()?))
            .ok_or(true)?;
        let significant = significant.trim_end_matches('0');
        if !(-9..=19).contains(&decimal) {
            return Err(true);
        }
        let value = if decimal <= 0 {
            format!("0.{}{significant}", "0".repeat((-decimal) as usize))
        } else if decimal as usize >= significant.len() {
            format!(
                "{significant}{}",
                "0".repeat(decimal as usize - significant.len())
            )
        } else {
            let (left, right) = significant.split_at(decimal as usize);
            format!("{left}.{right}")
        };
        let (whole, fraction) = value.split_once('.').unwrap_or((&value, ""));
        // The wire representation has at most 17 significant digits. A
        // denominator fitting u32 cannot need more than 31 factors of two.
        if significant.len() > 19 || fraction.len() > 31 {
            // More than 17 significant digits is never the shortest
            // binary64 spelling of a fraction.
            return Err(fraction.is_empty());
        }
        let divisor = 10u128
            .checked_pow(fraction.len().try_into().map_err(|_| true)?)
            .ok_or(true)?;
        let numerator = format!("{whole}{fraction}").parse().map_err(|_| true)?;
        Rational::reduced_wide(numerator, divisor).map_err(|_| true)?;
        Ok(value)
    }

    let exact = decimal(source)?;
    let number: Number = if exact.contains('.') {
        Number::from_f64(source.parse().map_err(|_| false)?).ok_or(false)?
    } else {
        exact.parse().map_err(|_| true)?
    };
    if decimal(&number_spelling(&number)) == Ok(exact) {
        Ok(number)
    } else {
        Err(false)
    }
}

fn number_spelling(number: &Number) -> String {
    number.as_u64().map_or_else(
        || decimal_spelling(number.as_f64().expect("finite number")),
        |n| n.to_string(),
    )
}

/// The canonical spelling of a binary64 value that is not an integer
/// (canonical, Section 2.4): the shortest decimal digit string that reads back as the
/// same value, of several the nearest to it (of two equally near, the one with
/// the even last digit); in fixed notation when the first digit has a decimal
/// exponent from -5 to 15, otherwise as one digit, an optional fraction, `e`
/// and the exponent (with `-` when negative).
pub(crate) fn decimal_spelling(value: f64) -> String {
    // The exact decimal expansion: a binary64 value has at most 767 digits.
    let exact = format!("{:.800e}", value.abs());
    let (mantissa, exponent) = exact.split_once('e').expect("scientific notation");
    let exact: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i32 = exponent.parse().expect("decimal exponent");
    let sign = if value < 0.0 { "-" } else { "" };
    // Only the two neighbours of the value need to be tried at each length:
    // when the nearer one on a side does not read back, none beyond it does.
    let (digits, length) = (1..=17)
        .find_map(|length| {
            let (head, rest) = exact.split_at(length);
            let below: u64 = head.parse().expect("at most 17 digits");
            let half = format!("5{}", "0".repeat(rest.len() - 1));
            let below_first = rest < half.as_str() || rest == half && below % 2 == 0;
            let above = below + 1;
            [below, above][..]
                .iter()
                .map(|&n| if below_first { n } else { below + above - n })
                .find(|n| {
                    let text = format!("{n}e{}", exponent + 1 - length as i32);
                    text.parse::<f64>() == Ok(value.abs())
                })
                .map(|n| (n.to_string(), length))
        })
        .expect("17 digits identify every binary64 value");
    // Rounding 9.9 up to 10 adds a digit.
    let exponent = exponent + (digits.len() as i32 - length as i32);
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    if (-5..=15).contains(&exponent) {
        let point = exponent + 1;
        let text = if point <= 0 {
            format!("0.{}{digits}", "0".repeat((-point) as usize))
        } else if point as usize >= digits.len() {
            format!("{digits}{}", "0".repeat(point as usize - digits.len()))
        } else {
            let (whole, fraction) = digits.split_at(point as usize);
            format!("{whole}.{fraction}")
        };
        format!("{sign}{text}")
    } else {
        let (first, rest) = digits.split_at(1);
        let fraction = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        format!("{sign}{first}{fraction}e{exponent}")
    }
}

fn valid_rules(value: &str) -> bool {
    if value == "unspecified" {
        return true;
    }
    let Some((name, version)) = value.rsplit_once('/') else {
        return false;
    };
    let version = !version.is_empty()
        && !version.starts_with('0')
        && version.bytes().all(|b| b.is_ascii_digit());
    version
        && (name == "standard"
            || name.contains('.')
                && name.split('.').all(|label| {
                    !label.is_empty()
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                }))
}

fn color(value: &str) -> Option<String> {
    let hex = value.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8)
        || !hex.bytes().all(|b| b.is_ascii_hexdigit())
        || hex.len() == 8 && hex.starts_with("00")
    {
        return None;
    }
    let upper = hex.to_ascii_uppercase();
    let hex = if upper.len() == 8 {
        upper.strip_prefix("FF").unwrap_or(&upper)
    } else {
        &upper
    };
    Some(format!("#{hex}"))
}

fn language(tag: &str) -> bool {
    const GRANDFATHERED: &[&str] = &[
        "art-lojban",
        "cel-gaulish",
        "en-gb-oed",
        "i-ami",
        "i-bnn",
        "i-default",
        "i-enochian",
        "i-hak",
        "i-klingon",
        "i-lux",
        "i-mingo",
        "i-navajo",
        "i-pwn",
        "i-tao",
        "i-tay",
        "i-tsu",
        "no-bok",
        "no-nyn",
        "sgn-be-fr",
        "sgn-be-nl",
        "sgn-ch-de",
        "zh-guoyu",
        "zh-hakka",
        "zh-min",
        "zh-min-nan",
        "zh-xiang",
    ];
    if GRANDFATHERED
        .iter()
        .any(|old| tag.eq_ignore_ascii_case(old))
    {
        return true;
    }
    let alpha = |s: &str| s.bytes().all(|b| b.is_ascii_alphabetic());
    let alnum = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric());
    let mut parts = tag.split('-').peekable();
    let primary = parts.next().expect("split always has one item");
    if !primary.eq_ignore_ascii_case("x") {
        if !(2..=8).contains(&primary.len()) || !alpha(primary) {
            return false;
        }
        if primary.len() <= 3 {
            for _ in 0..3 {
                if parts.next_if(|s| s.len() == 3 && alpha(s)).is_none() {
                    break;
                }
            }
        }
        parts.next_if(|s| s.len() == 4 && alpha(s));
        parts.next_if(|s| {
            (s.len() == 2 && alpha(s)) || (s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
        });
        let mut variants = std::collections::BTreeSet::new();
        while let Some(variant) = parts.next_if(|s| {
            ((5..=8).contains(&s.len()) || (s.len() == 4 && s.as_bytes()[0].is_ascii_digit()))
                && alnum(s)
        }) {
            if !variants.insert(variant.to_ascii_lowercase()) {
                return false;
            }
        }
        let mut extensions = std::collections::BTreeSet::new();
        while let Some(singleton) =
            parts.next_if(|s| s.len() == 1 && alnum(s) && !s.eq_ignore_ascii_case("x"))
        {
            let subtag = |s: &&str| (2..=8).contains(&s.len()) && alnum(s);
            if !extensions.insert(singleton.to_ascii_lowercase()) || parts.next_if(subtag).is_none()
            {
                return false;
            }
            while parts.next_if(subtag).is_some() {}
        }
        match parts.next() {
            None => return true,
            Some(s) if s.eq_ignore_ascii_case("x") => {}
            _ => return false,
        }
    }
    parts.peek().is_some() && parts.all(|s| (1..=8).contains(&s.len()) && alnum(s))
}
