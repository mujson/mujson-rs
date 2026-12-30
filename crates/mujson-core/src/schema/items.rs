use super::*;
use crate::codes::*;
use crate::message;
use crate::scalar::{Auto, Rule::*, STAFF};
use crate::DerivationRule as By;

const ITEM: &str = INVALID_ITEM;
const GRACE: &str = UNSUPPORTED_GRACE_CONTENT;
const MARK: &str = INVALID_MARK;
const PASS: &str = INVALID_NOTE_TIMES;
const REPEAT: &str = INVALID_NOTE_REPEAT_OWNER;
const DOTS: crate::scalar::Rule = Int(0, 8, ITEM);

/// One entry of a voice in a measure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Item {
    /// A note or rest.
    Note(Note),
    /// A chord: several heads sharing onset and duration.
    Chord(Chord),
    /// A tuplet enclosing further items.
    Tuplet(Tuplet),
    /// Invisible time with no printed content.
    Space(Space),
}

impl Wire for Item {
    const KINDS: Kinds = Kinds::NOTES;

    fn compact_len(&self) -> usize {
        match self {
            Self::Note(row) => row.compact_len(),
            Self::Chord(row) => row.compact_len(),
            Self::Tuplet(row) => row.compact_len(),
            Self::Space(row) => row.compact_len(),
        }
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        let fields = decode::object(value, path)?;
        match (
            fields.contains_key("note"),
            fields.contains_key("chord"),
            fields.contains_key("tuplet"),
            fields.contains_key("space"),
        ) {
            (true, false, false, false) => Note::process(value, path, ctx),
            (false, true, false, false) => {
                if let Some(note) = crate::order::singleton_chord(fields, path, ctx)? {
                    Note::process(value, &note, ctx)
                } else {
                    Chord::process(value, path, ctx)
                }
            }
            (false, false, true, false) => Tuplet::process(value, path, ctx),
            (false, false, false, true) => Space::process(value, path, ctx),
            _ => {
                const WORDS: &[&str] = &["note", "chord", "tuplet", "space"];
                Err(decode::one_of(INVALID_JSON, fields, WORDS, "item", path))
            }
        }
    }
}

/// One grace note or grace chord attached to an item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Grace {
    /// A single grace note.
    Note(GraceNote),
    /// A grace chord.
    Chord(GraceChord),
}

impl Wire for Grace {
    const KINDS: Kinds = Kinds::of(RecordKind::GraceNote);

    fn compact_len(&self) -> usize {
        match self {
            Self::Note(row) => row.compact_len(),
            Self::Chord(row) => row.compact_len(),
        }
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        let fields = decode::object(value, path)?;
        let refused = |message| Err(crate::Fault::new(GRACE, path, message));
        let note = fields.get("note").and_then(Value::as_str);
        if note.map(crate::NoteKind::of) == Some(crate::NoteKind::Rest) {
            return refused("A grace note cannot be a rest.".into());
        }
        if fields
            .get("chord")
            .and_then(Value::as_array)
            .is_some_and(|heads| heads.iter().any(|head| head["cue"] == true))
        {
            return refused("A grace chord cannot have cue heads.".into());
        }
        let not_here = [
            "cue",
            "graces",
            "tail_graces",
            "times",
            "of",
            "space",
            "tuplet",
        ];
        if let Some(field) = not_here.iter().find(|&&field| fields.contains_key(field)) {
            return refused(format!(
                "A grace note cannot have {}. It is a note or a chord with a written value.",
                message::quote(field)
            ));
        }
        let previous = std::mem::replace(&mut ctx.grace, true);
        let result = match (fields.contains_key("note"), fields.contains_key("chord")) {
            (true, false) => GraceNote::process(value, path, ctx),
            (false, true) => GraceChord::process(value, path, ctx),
            _ => Err(decode::one_of(
                GRACE,
                fields,
                &["note", "chord"],
                "grace note",
                path,
            )),
        };
        ctx.grace = previous;
        result
    }
}

record!(
    /// A note or rest.
    Note, "$group", Note {
    id [default]: Option<String>;
    /// The staff on which the head is written; omitted, the home staff of the voice (rule
    /// `note_staff`).
    staff [default]: Option<String> => SamePart(STAFF), Derived(&[By::NoteStaff]);
    /// The concert pitch, such as `C#4`, or `rest`, or the name of an unpitched instrument of the part.
    note: String => Note;
    #[serde(rename = "type")]
    r#type: WrittenValue;
    dots [default]: Option<u8> => DOTS, Default("0");
    times [default]: Option<Vec<u32>> => Times(PASS), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(REPEAT), Derived(&[By::PassSetOf]);
    /// Whether this is a cue note or cue rest, printed small and silent.
    cue [default]: Option<bool> => Default("false");
    /// The articulations, ornaments, technical signs and fermatas.
    marks [default]: Option<Vec<Mark>> => Empty;
    fingering [default]: Option<String> => Fingering;
    string [default]: Option<u32> => Int(1, i64::from(u32::MAX), INVALID_STRING_NUMBER);
    #[serde(serialize_with = "crate::layout::optional_items")]
    graces [default]: Option<Vec<Grace>> => Empty;
    #[serde(serialize_with = "crate::layout::optional_items")]
    tail_graces [default]: Option<Vec<Grace>> => Empty;
});
record!(
    /// A chord; with one head it is read as a single note.
    Chord, "$group" {
    #[serde(rename = "type")]
    r#type: WrittenValue;
    dots [default]: Option<u8> => DOTS, Default("0");
    times [default]: Option<Vec<u32>> => Times(PASS), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(REPEAT), Derived(&[By::PassSetOf]);
    /// The marks of the whole chord: articulations, breaths and fermatas.
    marks [default]: Option<Vec<Mark>> => Empty;
    #[serde(serialize_with = "crate::layout::optional_items")]
    graces [default]: Option<Vec<Grace>> => Empty;
    /// The heads of the chord.
    #[serde(serialize_with = "crate::layout::items")]
    chord: Vec<Head> => Count(2, usize::MAX, INVALID_CHORD);
    #[serde(serialize_with = "crate::layout::optional_items")]
    tail_graces [default]: Option<Vec<Grace>> => Empty;
});
record!(
    /// A head of a chord.
    Head, "$record", Note {
    id [default]: Option<String>;
    /// The staff on which the head is written; omitted, the home staff of the voice (rule
    /// `note_staff`), or in a grace chord the staff of its host (rule `grace_staff`).
    staff [default]: Option<String> => SamePart(STAFF), Derived(&[By::NoteStaff, By::GraceStaff]);
    /// The concert pitch, such as `C#4`, or the name of an unpitched instrument of the part.
    note: String => Note;
    /// Whether this is a cue head, printed small and silent.
    cue [default]: Option<bool> => Default("false");
    /// The marks of this head: ornaments and technical signs.
    marks [default]: Option<Vec<Mark>> => Empty;
    fingering [default]: Option<String> => Fingering;
    string [default]: Option<u32> => Int(1, i64::from(u32::MAX), INVALID_STRING_NUMBER);
});
record!(
    /// A grace note, which takes no musical time.
    GraceNote, "$record", Note {
    id [default]: Option<String>;
    /// The staff on which the head is written; omitted, that of its host (rule `grace_staff`).
    staff [default]: Option<String> => SamePart(STAFF), Derived(&[By::GraceStaff]);
    /// The concert pitch, such as `C#4`, or the name of an unpitched instrument of the part.
    note: String => Note;
    #[serde(rename = "type")]
    r#type: WrittenValue;
    dots [default]: Option<u8> => DOTS, Default("0");
    /// The articulations, ornaments, technical signs and fermatas.
    marks [default]: Option<Vec<Mark>> => Empty;
    fingering [default]: Option<String> => Fingering;
    string [default]: Option<u32> => Int(1, i64::from(u32::MAX), INVALID_STRING_NUMBER);
    /// Whether the stem has a slash.
    slash [default]: Option<bool> => Default("false");
});
record!(
    /// A grace chord, which takes no musical time.
    GraceChord, "$record" {
    #[serde(rename = "type")]
    r#type: WrittenValue;
    dots [default]: Option<u8> => DOTS, Default("0");
    /// The marks of the whole chord: articulations, breaths and fermatas.
    marks [default]: Option<Vec<Mark>> => Empty;
    /// Whether the stem has a slash.
    slash [default]: Option<bool> => Default("false");
    /// The heads of the chord, at least two.
    chord: Vec<Head> => Count(2, usize::MAX, INVALID_CHORD);
});
record!(
    /// A tuplet.
    Tuplet, "$group" {
    /// The ratio `actual:normal`, such as `3:2` for a triplet.
    tuplet: String => Tuplet;
    /// The items, which fill the tuplet.
    #[serde(serialize_with = "crate::layout::items")]
    items: Vec<Item> => Count(0, 64, INVALID_TUPLET);
});
record!(
    /// Time in a voice in which nothing is printed or played.
    Space, "$record" {
    /// The length in quarter notes.
    space: String => Ratio(true, INVALID_DURATION);
});

const AUX: &str = "natural flat sharp flat_flat double_sharp";
const ACCIDENTALS: &str = "sharp natural flat double_sharp flat_flat quarter_flat quarter_sharp three_quarters_flat three_quarters_sharp sharp_down sharp_up natural_down natural_up flat_down flat_up double_sharp_down double_sharp_up flat_flat_down flat_flat_up arrow_down arrow_up triple_sharp triple_flat slash_quarter_sharp slash_sharp slash_flat double_slash_flat sharp_1 sharp_2 sharp_3 sharp_5 flat_1 flat_2 flat_3 flat_4 sori koron";

/// A mark on a note, chord or head: a bare kind name or an object with details.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Mark {
    /// A mark written as its kind alone, such as `"staccato"`.
    Bare(MarkKind),
    /// A mark written as an object with fields.
    Detail(Box<MarkDetail>),
}
/// A mark with details, written as an object with a single key naming the kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkDetail {
    /// `{"fermata": ...}`
    Fermata(Fermata),
    /// `{"other_articulation": ...}`
    OtherArticulation(OtherArticulation),
    /// `{"other_ornament": ...}`
    OtherOrnament(OtherOrnament),
    /// `{"trill": ...}`
    Trill(Trill),
    /// `{"mordent": ...}`
    Mordent(Mordent),
    /// `{"inverted_mordent": ...}`
    InvertedMordent(Mordent),
    /// `{"turn": ...}`
    Turn(Turn),
    /// `{"inverted_turn": ...}`
    InvertedTurn(Turn),
    /// `{"delayed_turn": ...}`
    DelayedTurn(Turn),
    /// `{"delayed_inverted_turn": ...}`
    DelayedInvertedTurn(Turn),
    /// `{"accidental_mark": ...}`
    AccidentalMark(AccidentalMark),
}

impl Mark {
    /// The mark's kind, whether written bare or with details.
    pub fn kind(&self) -> MarkKind {
        match self {
            Self::Bare(kind) => *kind,
            Self::Detail(detail) => match detail.as_ref() {
                MarkDetail::Fermata(_) => MarkKind::Fermata,
                MarkDetail::OtherArticulation(_) => MarkKind::OtherArticulation,
                MarkDetail::OtherOrnament(_) => MarkKind::OtherOrnament,
                MarkDetail::Trill(_) => MarkKind::Trill,
                MarkDetail::Mordent(_) => MarkKind::Mordent,
                MarkDetail::InvertedMordent(_) => MarkKind::InvertedMordent,
                MarkDetail::Turn(_) => MarkKind::Turn,
                MarkDetail::InvertedTurn(_) => MarkKind::InvertedTurn,
                MarkDetail::DelayedTurn(_) => MarkKind::DelayedTurn,
                MarkDetail::DelayedInvertedTurn(_) => MarkKind::DelayedInvertedTurn,
                MarkDetail::AccidentalMark(_) => MarkKind::AccidentalMark,
            },
        }
    }

    pub(crate) fn auxiliary_accidental(&self, lower: bool) -> Option<&str> {
        let Self::Detail(detail) = self else {
            return None;
        };
        macro_rules! auxiliary {
            ($row:expr) => {
                if lower {
                    $row.lower_accidental.as_deref()
                } else {
                    $row.accidental.as_deref()
                }
            };
        }
        match detail.as_ref() {
            MarkDetail::Trill(row) => auxiliary!(row),
            MarkDetail::Mordent(row) | MarkDetail::InvertedMordent(row) => auxiliary!(row),
            MarkDetail::Turn(row)
            | MarkDetail::InvertedTurn(row)
            | MarkDetail::DelayedTurn(row)
            | MarkDetail::DelayedInvertedTurn(row) => auxiliary!(row),
            _ => None,
        }
    }

    pub(crate) fn articulation_entries(&self) -> Option<usize> {
        match self {
            Self::Detail(detail) => match detail.as_ref() {
                MarkDetail::OtherArticulation(row) => Some(row.texts.len()),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The error of a word that is no mark. The marks are listed, and one of them is suggested, in a form
/// that is accepted.
fn unknown_mark(word: &str, path: &Path) -> crate::Fault {
    let error = message::unknown_value(MARK, word, path);
    let word = word.to_owned();
    error.with_advice(move |_, search| {
        let near = search.near(&word, MarkKind::WORDS.iter().copied());
        let hint = near.first().and_then(|word| word.parse::<MarkKind>().ok());
        let hint = hint.map_or_else(String::new, |kind| {
            let form = match kind.required_detail() {
                Some((_, example)) => example.into(),
                None => message::quote(kind.as_str()),
            };
            format!(" Did you mean {form}?")
        });
        let bare = MarkKind::WORDS.iter().copied().filter(|word| {
            word.parse::<MarkKind>()
                .is_ok_and(|kind| kind.required_detail().is_none())
        });
        let bare: Vec<_> = bare.collect();
        let list = message::choices(&bare, &word, search);
        format!(" Allowed: {list}.{hint}")
    })
}

impl Wire for Mark {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        let failure = |message| Err(crate::Fault::new(MARK, path, message));
        let (tag, args) = if let Some(bare) = value.as_str() {
            return match bare.parse::<MarkKind>() {
                Ok(kind) => match kind.required_detail() {
                    Some((what, example)) => failure(format!(
                        "The mark {} needs {what}. For example, write {example}.",
                        message::quote(bare)
                    )),
                    None => Ok(()),
                },
                Err(()) => Err(unknown_mark(bare, path)),
            };
        } else {
            let fields = decode::object(value, path)?;
            if fields.len() != 1 {
                return failure(format!(
                    "This mark is an object with {}. It must have exactly one, the kind of the \
                     mark, such as {{\"trill\": {{…}}}}.",
                    message::count(fields.len(), "field", "fields")
                ));
            }
            fields.iter_mut().next().unwrap()
        };
        let empty = args.as_object().is_some_and(serde_json::Map::is_empty);
        let Ok(kind) = tag.parse::<MarkKind>() else {
            return Err(unknown_mark(tag, path));
        };
        let params = &path.field(kind.as_str());
        match kind {
            MarkKind::Fermata => Fermata::process(args, params, ctx)?,
            MarkKind::OtherArticulation => OtherArticulation::process(args, params, ctx)?,
            MarkKind::OtherOrnament => OtherOrnament::process(args, params, ctx)?,
            MarkKind::Trill => Trill::process(args, params, ctx)?,
            MarkKind::Mordent | MarkKind::InvertedMordent => Mordent::process(args, params, ctx)?,
            MarkKind::Turn
            | MarkKind::InvertedTurn
            | MarkKind::DelayedTurn
            | MarkKind::DelayedInvertedTurn => Turn::process(args, params, ctx)?,
            MarkKind::AccidentalMark => AccidentalMark::process(args, params, ctx)?,
            _ if empty => {}
            _ => {
                return failure(format!(
                    "The mark {0} has no details. Write it as the string {0}.",
                    message::quote(tag)
                ));
            }
        }
        if args.as_object().is_some_and(serde_json::Map::is_empty) {
            if empty {
                ctx.notice(
                    "equivalent_spelling",
                    path,
                    format_args!(
                        "The mark is written as an object without details. The canonical form \
                         writes the string {}.",
                        message::quote(tag)
                    ),
                );
            }
            *value = Value::String(tag.clone());
        }
        Ok(())
    }
}

record!(
    /// The parameters of the mark `fermata`.
    Fermata, "$record" {
    /// The shape of the fermata.
    shape [default]: Option<FermataShape> => Default(FermataShape::Normal.as_str());
});
record!(
    /// The parameters of the mark `other_articulation`.
    OtherArticulation, "$record" {
    /// The texts, in printed order.
    texts: Vec<MarkText> => Count(1, usize::MAX, INVALID_MARK_TEXT);
});
record!(
    /// The parameters of the mark `other_ornament`.
    OtherOrnament, "$record" {
    /// The text, printed as written.
    text: String => Print(false, Auto::Forbid, INVALID_MARK_TEXT);
});
record!(
    /// The parameters of the mark `trill`.
    #[derive(Default)] Trill, "$record" {
    lower_accidental [default]: Option<String> => OneOf(AUX, MARK);
    /// A text printed with the sign; it does not change its meaning.
    text [default]: Option<String> => Print(false, Auto::Forbid, INVALID_MARK_TEXT);
    accidental [default]: Option<String> => OneOf(AUX, MARK);
});
record!(
    /// The parameters of a mordent.
    #[derive(Default)] Mordent, "$record" {
    /// Whether it is a long mordent.
    long [default]: Option<bool> => Default("false");
    lower_accidental [default]: Option<String> => OneOf(AUX, MARK);
    /// A text printed with the sign; it does not change its meaning.
    text [default]: Option<String> => Print(false, Auto::Forbid, INVALID_MARK_TEXT);
    accidental [default]: Option<String> => OneOf(AUX, MARK);
    /// The side from which the mordent starts.
    approach [default]: Option<Placement> => Vocabulary(MARK);
    /// The side on which the mordent ends.
    departure [default]: Option<Placement> => Vocabulary(MARK);
});
record!(
    /// The parameters of a turn.
    #[derive(Default)] Turn, "$record" {
    lower_accidental [default]: Option<String> => OneOf(AUX, MARK);
    /// A text printed with the sign; it does not change its meaning.
    text [default]: Option<String> => Print(false, Auto::Forbid, INVALID_MARK_TEXT);
    accidental [default]: Option<String> => OneOf(AUX, MARK);
    /// Whether the turn has a vertical stroke.
    slash [default]: Option<bool> => Default("false");
});
record!(
    /// The parameters of the mark `accidental_mark`.
    AccidentalMark, "$record" {
    /// The free-standing accidental.
    accidental: String => OneOf(ACCIDENTALS, MARK);
});

/// Plain text of a mark, such as the text of an `other_articulation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MarkText(
    /// The text.
    pub String,
);

impl Wire for MarkText {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        String::process(value, path, ctx)?;
        Plain(false, INVALID_MARK_TEXT).apply(value, path, ctx)?;
        Ok(())
    }
}

impl Note {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(note: String, r#type: WrittenValue) -> Self {
        Self {
            id: None,
            staff: None,
            note,
            r#type,
            dots: None,
            times: None,
            of: None,
            cue: None,
            marks: None,
            fingering: None,
            string: None,
            graces: None,
            tail_graces: None,
        }
    }
}

impl Chord {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(r#type: WrittenValue, chord: Vec<Head>) -> Self {
        Self {
            r#type,
            dots: None,
            times: None,
            of: None,
            marks: None,
            graces: None,
            chord,
            tail_graces: None,
        }
    }
}

impl GraceChord {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(r#type: WrittenValue, chord: Vec<Head>) -> Self {
        Self {
            r#type,
            dots: None,
            marks: None,
            slash: None,
            chord,
        }
    }
}

impl GraceNote {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(note: String, r#type: WrittenValue) -> Self {
        Self {
            id: None,
            staff: None,
            note,
            r#type,
            dots: None,
            marks: None,
            fingering: None,
            string: None,
            slash: None,
        }
    }
}

impl Head {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(note: String) -> Self {
        Self {
            id: None,
            staff: None,
            note,
            cue: None,
            marks: None,
            fingering: None,
            string: None,
        }
    }
}
