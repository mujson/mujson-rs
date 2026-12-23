//! Scalar field grammar and the shared checks used in the record tables.
use crate::codes::*;
use crate::decode::{Context, Result};
use crate::input::child;
use crate::names::{self, target, Owner, RecordKind::*, Target};
use crate::printed_text::{self, PrintedText};
use crate::{text, Diagnostic};
use serde_json::{Number, Value};
use std::fmt;
use std::str::FromStr;

pub(crate) const MEASURE: Target = target(&[Measure], INVALID_ANCHOR_POSITION);
pub(crate) const NOTE: Target = target(&[Note, GraceNote], INVALID_ANCHOR_EVENT);
pub(crate) const STAFF: Target = target(&[Staff, OssiaStaff], INVALID_STAFF_REFERENCE);
pub(crate) const PART: Target = target(&[Part], INVALID_CONTEXT);
pub(crate) const SCOPE: Target = target(&[Part, Staff, OssiaStaff, Voice], INVALID_SCOPE);
pub(crate) const STAFF_SCOPE: Target = target(&[Part, Staff, OssiaStaff], INVALID_SCOPE);
pub(crate) const PART_SCOPE: Target = target(&[Part], INVALID_SCOPE);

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
    Pitch(PitchKind),
    MetronomeValue,
    Tuplet,
    Meter,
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

#[derive(Clone, Copy)]
pub(crate) enum PitchKind {
    Note,
    Pitched,
    Natural,
}

impl Rule {
    pub(crate) fn apply(
        self,
        value: &mut Value,
        path: &str,
        ctx: &mut Context<'_>,
    ) -> Result<bool> {
        use Rule::*;
        let error = |code, message| Diagnostic::error(code, path, message);
        let string = value.as_str().unwrap_or_default();
        let mut canonical = None;
        let mut notice = "equivalent_spelling";
        match self {
            Required(_) => {}
            Empty => {
                if value.as_array().is_some_and(Vec::is_empty)
                    || value.as_object().is_some_and(serde_json::Map::is_empty)
                {
                    ctx.notice("empty_collection", path);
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
                    ctx.notice("fixed_default", path);
                    return Ok(true);
                }
            }
            Vocabulary(_) => {}
            Derived(rules) => ctx.relative_default(path, rules),
            Stated => ctx.relative_default(path, &[]),
            OneOf(words, code) => {
                if !words.split_ascii_whitespace().any(|word| word == string) {
                    return Err(error(code, "Value is outside the permitted vocabulary"));
                }
            }
            Int(low, high, code) => {
                if !value.as_i64().is_some_and(|n| (low..=high).contains(&n)) {
                    return Err(error(code, "Integer is outside the permitted range"));
                }
            }
            Count(low, high, code) => {
                if !value
                    .as_array()
                    .is_some_and(|items| (low..=high).contains(&items.len()))
                {
                    return Err(error(code, "List length is outside the permitted range"));
                }
            }
            Ratio(positive, code) => {
                let ratio = string
                    .parse::<Rational>()
                    .map_err(|why| rational_error(INVALID_RATIONAL, path, why))?;
                if ratio < Rational::ZERO || (positive && ratio == Rational::ZERO) {
                    return Err(error(code, "Rational value is outside the permitted range"));
                }
                notice = "rational_spelling";
                canonical = Some(ratio.to_string());
            }
            Local(code) => {
                let cut = string
                    .parse::<Cut>()
                    .map_err(|why| rational_error(code, path, why))?;
                notice = "rational_spelling";
                canonical = Some(cut.to_string());
            }
            Position(keep_zero, code) => {
                let (name, _) = position(string).map_err(|why| rational_error(code, path, why))?;
                ctx.reference(name, path, target(MEASURE.kinds, code), Owner::Any);
                ctx.cuts.push((path.into(), code, keep_zero));
            }
            NotePoint(target, allow_end) => {
                let (name, cut) =
                    position(string).map_err(|why| rational_error(target.code, path, why))?;
                match cut {
                    Cut::End if allow_end => {}
                    Cut::Offset(Rational::ZERO) => {
                        if string.contains('@') {
                            notice = "zero_position_offset";
                            canonical = Some(name.into());
                        }
                    }
                    _ => return Err(error(INVALID_ANCHOR_POSITION, "Invalid note edge")),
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
                let owner = path.ends_with("/of");
                for end in &ends {
                    ctx.reference(end, path, target(MEASURE.kinds, code), Owner::Any);
                }
                ctx.ranges.push(names::RangeReference {
                    ends,
                    owner,
                    pointer: path.into(),
                    code,
                });
            }
            Times(code) => {
                let items = value.as_array_mut().expect("times is an array");
                let mut times: Vec<_> = items.iter().map(|n| n.as_u64().unwrap_or(0)).collect();
                let ordered = times.is_sorted();
                times.sort_unstable();
                if times.is_empty() || times[0] == 0 || times.windows(2).any(|p| p[0] == p[1]) {
                    return Err(error(code, "Times must be distinct positive integers"));
                }
                if !ordered {
                    ctx.notice("record_order", path);
                    *items = times.into_iter().map(Value::from).collect();
                }
                return Ok(false);
            }
            Ref(target) | SamePart(target) => {
                let owner = if matches!(self, SamePart(_)) {
                    path.strip_prefix("/music/parts/")
                        .and_then(|tail| tail.split('/').next()?.parse().ok())
                        .or(ctx.part)
                        .map(Owner::Part)
                        .unwrap_or_default()
                } else {
                    Owner::Any
                };
                ctx.reference(string, path, target, owner);
            }
            RefList(target) => {
                for (i, name) in value.as_array().expect("reference list").iter().enumerate() {
                    ctx.reference(
                        name.as_str().expect("reference name"),
                        &child(path, i),
                        target,
                        Owner::Any,
                    );
                }
            }
            Distinct(code) => {
                let mut seen = std::collections::BTreeSet::new();
                let names = value.as_array().expect("name list");
                for (i, name) in names.iter().enumerate() {
                    if !seen.insert(name.as_str()) {
                        return Err(Diagnostic::error(
                            code,
                            &child(path, i),
                            "The names of this list must be distinct",
                        ));
                    }
                }
            }
            Key => {
                let mut steps = 0u8;
                for accidental in value.as_array().expect("key signature list") {
                    let parsed = accidental.as_str().and_then(pitch_class);
                    let Some((step, _)) = parsed else {
                        return Err(error(INVALID_CONTEXT, "Invalid key accidental"));
                    };
                    if steps & (1 << step) != 0 {
                        return Err(error(INVALID_CONTEXT, "Duplicate step in key signature"));
                    }
                    steps |= 1 << step;
                }
            }
            Pitch(kind) => {
                canonical = Some(pitch(string, kind).ok_or_else(|| {
                    error(
                        INVALID_PITCH_SPELLING,
                        "Invalid pitch spelling or MIDI range",
                    )
                })?);
            }
            MetronomeValue => {
                let name = string.trim_end_matches('.');
                let valid = name
                    .parse::<WrittenValue>()
                    .is_ok_and(|value| value != WrittenValue::Measure);
                if !valid || string.len() - name.len() > 8 {
                    return Err(error(INVALID_NOTATED_DURATION, "Invalid written duration"));
                }
            }
            Tuplet => {
                let (actual, normal) = string
                    .split_once(':')
                    .and_then(|(a, n)| Some((digits::<u8>(a)?, digits::<u8>(n)?)))
                    .filter(|(a, n)| (1..=64).contains(a) && (1..=64).contains(n))
                    .ok_or_else(|| {
                        error(
                            INVALID_TUPLET,
                            "Expected an actual:normal ratio with both numbers in 1..=64",
                        )
                    })?;
                canonical = Some(format!("{actual}:{normal}"));
            }
            Meter => {
                canonical = Some(
                    self::Meter::parse(string)
                        .map_err(|code| error(code, "Invalid written time signature"))?
                        .to_string(),
                );
            }
            Transpose => {
                canonical = Some(
                    transpose(string)
                        .ok_or_else(|| error(INVALID_CONTEXT, "Invalid transposition interval"))?,
                );
            }
            Bpm => {
                let display = value.to_string();
                let original = ctx.source.numbers.get(path).copied().unwrap_or(&display);
                let number = bpm(original).map_err(|capacity| {
                    if capacity {
                        error(
                            RESOURCE_LIMIT,
                            "BPM exceeds the exact rational range of this implementation",
                        )
                    } else {
                        error(
                            INVALID_SCORE_TEMPO_POINT,
                            "BPM requires a positive integer or the shortest binary64 decimal",
                        )
                    }
                })?;
                if number_spelling(&number) != original {
                    ctx.notice("equivalent_spelling", path);
                }
                *value = Value::Number(number);
                return Ok(false);
            }
            Dynamic => {
                if printed_text::dynamic_glyphs(string).is_none() {
                    return Err(error(INVALID_DIRECTION, "Unknown standard dynamic value"));
                }
            }
            Harmony => {
                canonical = Some(
                    crate::harmony::ChordSymbol::parse(string)
                        .ok_or_else(|| error(INVALID_DIRECTION, "Invalid chord symbol"))?
                        .to_string(),
                );
            }
            Rules => {
                if !valid_rules(string) {
                    return Err(error(
                        INVALID_DERIVATION_RULES,
                        "Expected a rule set named by its domain and positive version",
                    ));
                }
                if !matches!(string, "standard/1" | "unspecified") {
                    ctx.notice("unknown_derivation_rules", path);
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
                    return Err(error(INVALID_FINGERING, "Fingering requires digits 0–5, hyphens within a change and single spaces between items"));
                }
            }
            Metadata => {
                if string.len() > 4 * 1024 * 1024 {
                    return Err(error(INVALID_SCORE_METADATA, "Metadata exceeds 4 MiB"));
                }
                if !string.chars().all(text::xml_character) {
                    return Err(error(
                        INVALID_SCORE_METADATA,
                        "Metadata contains a character unavailable in XML",
                    ));
                }
            }
            Plain(allow_empty, code) => {
                if (!allow_empty || !string.is_empty()) && text::blank(string)
                    || !string
                        .chars()
                        .all(|c| text::xml_character(c) && !printed_text::is_private_use(c))
                {
                    return Err(error(code, "Expected visible XML text"));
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
                    Diagnostic::error(code, path, format!("{} at byte {}", why.reason, why.byte))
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
                    return Err(error(code, "Printed text must be visible"));
                }
                if printed.has_auto() && matches!(auto, Auto::Forbid) {
                    return Err(error(
                        PRINTED_TEXT_AUTO_UNAVAILABLE,
                        "Printed text has no default for ${auto}",
                    ));
                }
                if printed.is_auto() && matches!(auto, Auto::Omit) {
                    ctx.notice("equivalent_spelling", path);
                    return Ok(true);
                }
                canonical = Some(printed.to_string());
            }
            Color => {
                canonical = Some(color(string).ok_or_else(|| {
                    error(
                        INVALID_APPEARANCE_PROPERTIES,
                        "Expected #RRGGBB or a nontransparent #AARRGGBB",
                    )
                })?);
            }
            Language(code) => {
                if !language(string) {
                    return Err(error(code, "Invalid language tag"));
                }
            }
        }
        if let Some(canonical) = canonical.filter(|canonical| canonical != string) {
            ctx.notice(notice, path);
            *value = Value::String(canonical);
        }
        Ok(false)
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
            return Err("Rational denominator is zero");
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

/// Refuse a rational or a cut with `code`, or as a capacity finding.
fn rational_error(code: &'static str, path: &str, why: &'static str) -> Diagnostic {
    let code = if beyond_capacity(why) {
        RESOURCE_LIMIT
    } else {
        code
    };
    Diagnostic::error(code, path, why)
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
            return Err("Cut must be nonnegative");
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
        return Err("Position requires an unambiguous measure name");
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
    /// An unpitched instrument such as `"snare_drum"`.
    Unpitched,
}

impl NoteKind {
    /// Classify the value of a `note` field.
    pub fn of(note: &str) -> Self {
        match note {
            "rest" => Self::Rest,
            "snare_drum" => Self::Unpitched,
            _ => Self::Pitched,
        }
    }

    pub(crate) fn record_kind(self, grace: bool) -> crate::RecordKind {
        use crate::RecordKind;
        match self {
            Self::Rest => RecordKind::Rest,
            Self::Unpitched => RecordKind::Unpitched,
            Self::Pitched if grace => RecordKind::GraceNote,
            Self::Pitched => RecordKind::Note,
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

fn pitch(name: &str, kind: PitchKind) -> Option<String> {
    if matches!(kind, PitchKind::Note) && NoteKind::of(name) != NoteKind::Pitched {
        return Some(name.into());
    }
    let pitch = Pitch::parse(name)?;
    (pitch.valid_written() && (!matches!(kind, PitchKind::Natural) || pitch.alter == 0))
        .then(|| pitch.spelling())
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
