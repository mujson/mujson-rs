//! Leaves out written values that the derivation rules give anyway (canonical, Section 1).
use crate::appearance::{address_is_content, default_glyph, only_address, MarkSides};
use crate::decode::Context;
use crate::derivations::{basic, Inputs};
use crate::index::default_groups;
use crate::input::Source;
use crate::printed_text::{
    ending_label, jump_label, printed_glyph, span_label, Emphasis, PrintRun, PrintedText, SpanLabel,
};
use crate::schema::{AppearanceRow, Document, EventStyle, MarkKind, NotationSize, TimeFormStyle};
use crate::semantic::Head;
use crate::time_signatures::{self, TimeSignature};
use crate::{
    harmony, DerivationAddress, DerivationRule, DerivationSubpart, Meter, Prediction, Rational,
    RecordKind, Score,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The rule set that this crate knows.
pub(crate) const STANDARD: &str = "standard/1";

/// The result of [`drop_derived`].
#[derive(Debug)]
#[non_exhaustive]
pub struct Dropped {
    /// The score without the values that were left out.
    pub score: Score,
    /// How many written values were left out.
    pub count: usize,
}

/// The error of [`drop_derived`]: the score declares another rule set than `standard/1`, so
/// this crate does not know which written values are derived anyway.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RulesNotStandard {
    /// The declared `derivation_rules`.
    pub declared: String,
}

impl std::fmt::Display for RulesNotStandard {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "the score declares the derivation rules {:?}; only those of {STANDARD:?} tell which \
             written values are derived anyway",
            self.declared
        )
    }
}

impl std::error::Error for RulesNotStandard {}

/// Leave out every written value that equals the one the rules or the text of the specification
/// give without it (core, Section 3.2). A row of `appearance` that keeps only its address goes
/// too, but one of `shared_stem` stays: its `items` make the shared stem.
///
/// Leaving the values out preserves what is printed and played.
///
/// The result is idempotent: a second call leaves nothing out.
///
/// Three kinds of values have more to them than one rule:
///
/// - `times`, with the `of` beside it, goes where it leaves nothing out in any reading; the rule
///   lists the passes of the printed one;
/// - a value for several objects, such as the row of two endings that begin together, goes where
///   it equals the value of each;
/// - a key signature, time signature or barline goes when it equals the one that would hold without it
///   because a wider scope writes one at the same cut: that of the part, or else that of the whole
///   score, which for time signatures is the `time` of the measure.
///
/// What no rule gives is not compared: names, the content of the score, and what is left to the
/// program that draws, such as colours. A key, clef or time signature that says again what is in
/// force stays, because it is printed. The values that were left out follow the rules again when
/// the score is edited.
///
/// If the reduced score fails a check, the original score is returned with a count of zero.
///
/// # Errors
///
/// Returns [`RulesNotStandard`] when the score declares another rule set than `standard/1`.
pub fn drop_derived(score: &Score) -> Result<Dropped, RulesNotStandard> {
    let declared = &score.document().derivation_rules;
    if declared != STANDARD {
        return Err(RulesNotStandard {
            declared: declared.clone(),
        });
    }
    let (document, count) = without_derived(&Inputs::new(score));
    // A join on the lower pair may need the written break after the upper
    // note. The check catches such dependencies between omissions.
    match crate::check(document) {
        Ok(score) => Ok(Dropped { score, count }),
        Err(_) => Ok(Dropped {
            score: crate::check(score.document().clone()).expect("the original score was checked"),
            count: 0,
        }),
    }
}

/// The document without the written values that hold without being written, and their number.
/// The declared rules must be known.
pub(crate) fn without_derived(input: &Inputs<'_>) -> (Document, usize) {
    let mut document = serde_json::to_value(input.document).expect("records serialize");
    let mut ctx = Context::new(Source::default());
    ctx.relative_defaults = Some(Vec::new());
    ctx.read_again(document.clone());
    let mut fields = ctx.relative_defaults.unwrap_or_default();
    let mut defaults = Defaults::new(input, &document, &fields);
    fields.retain(|(path, rules)| defaults.gives(path, rules));
    let rows = repeated_rows(input, &document, &fields);
    let count = fields.len() + rows.len();
    let paths = fields.iter().map(|(path, _)| path.as_str());
    remove_all(&mut document, paths, rows);
    let document = serde_json::from_value(document).expect("a document without some fields");
    (document, count)
}

/// The values of a rule by the pointer and the component of their address.
struct Table(BTreeMap<String, Vec<(Option<DerivationSubpart>, Value)>>);

impl Table {
    fn new(values: Vec<Prediction>) -> Self {
        let mut table = BTreeMap::<_, Vec<_>>::new();
        for Prediction { address, value } in values {
            let row = (address.subpart, value);
            table.entry(address.pointer).or_default().push(row);
        }
        Self(table)
    }

    /// The value at an address.
    fn at(&self, address: &DerivationAddress) -> Option<&Value> {
        let rows = self.0.get(&address.pointer)?;
        let row = rows.iter().find(|(subpart, _)| *subpart == address.subpart);
        row.map(|(_, value)| value)
    }
}

/// A value that holds without being written.
enum Default {
    Value(Value),
    /// One run of printed text: what `${auto}` inserts (core, Section 3.10).
    Text(PrintRun),
}

impl Default {
    fn is(&self, written: &Value) -> bool {
        match (self, written) {
            (Self::Text(run), _) => is_run(written, run),
            (Self::Value(Value::String(a)), Value::String(b)) if a != b => {
                let rational = |text: &str| text.parse::<Rational>().ok();
                rational(a).is_some_and(|a| Some(a) == rational(b))
            }
            (Self::Value(value), _) => value == written,
        }
    }
}

struct Defaults<'a> {
    input: &'a Inputs<'a>,
    written: Value,
    tables: BTreeMap<DerivationRule, Table>,
    /// The records whose `times` leave nothing out.
    idle: BTreeSet<String>,
    sides: MarkSides<'a>,
}

impl<'a> Defaults<'a> {
    fn new(
        input: &'a Inputs<'a>,
        written: &Value,
        fields: &[(String, &'static [DerivationRule])],
    ) -> Self {
        let rules: BTreeSet<_> = fields.iter().flat_map(|&(_, rules)| rules).collect();
        let tables = rules.into_iter();
        Self {
            input,
            written: written.clone(),
            tables: tables
                .map(|&rule| (rule, Table::new(rule.evaluate(input))))
                .collect(),
            idle: input.routes().idle_times(input.document, input.index()),
            sides: None,
        }
    }

    /// Whether the value of this field holds also when it is not written.
    fn gives(&mut self, path: &str, rules: &[DerivationRule]) -> bool {
        let steps = path.strip_prefix("/appearance/").map(|path| {
            let mut steps = path.splitn(3, '/');
            [(); 3].map(|()| steps.next().unwrap_or_default())
        });
        let Some([table, row, field]) = steps else {
            let (record, field) = path.rsplit_once('/').expect("the pointer of a field");
            return self.gives_content(record, field, rules);
        };
        let row = row.parse().expect("the index of a row");
        let appearance = self.input.document.appearance.as_ref();
        let style = appearance.and_then(|tables| tables.row(table, row));
        let style = style.expect("a row of appearance");
        let written = self.written.pointer(path).expect("a written field").clone();
        let wider = self.above(style, field);
        let inherited = wider.and_then(|row| self.written.pointer(&format!("{row}/{field}")));
        // Compare the beat groups the two spellings make.
        if let ("grouping", AppearanceRow::TimeFormStyle(row)) = (field, style) {
            let Some(signature) = self.signature(row) else {
                return false;
            };
            let Some(written) = row.grouping.as_deref() else {
                return false;
            };
            let groups = match inherited.and_then(Value::as_str) {
                Some(above) => Meter::parse(above),
                None => Meter::parse(signature.time).map(|time| default_groups(&time)),
            };
            return groups.is_ok_and(|groups| {
                Meter::parse(written)
                    .is_ok_and(|stated| stated.beat_groups().eq(groups.beat_groups()))
            });
        }
        if let Some(value) = inherited {
            return *value == written;
        }
        if rules.is_empty() || field == "text" {
            let default = self.stated(style, field);
            return default.is_some_and(|default| default.is(&written));
        }
        let field = field.rsplit('/').next().expect("the name of a field");
        styled(self.input, style)
            .is_some_and(|objects| self.ruled(&objects, field, rules, &written))
    }

    fn gives_content(&self, record: &str, field: &str, rules: &[DerivationRule]) -> bool {
        let row = self.written.pointer(record).expect("a record");
        if field == "times" {
            let of = row.get("of").is_none()
                || self.gives_content(record, "of", &[DerivationRule::PassSetOf]);
            return of && self.idle.contains(record);
        }
        if rules.is_empty() {
            return default_text(record, row).is_some_and(|run| is_run(&row[field], &run));
        }
        let object = DerivationAddress {
            pointer: record.into(),
            name: None,
            subpart: None,
        };
        self.ruled(&[object], field, rules, &row[field])
    }

    /// Whether a rule gives the value for each of the objects. Each rule of a field is for others.
    fn ruled(
        &self,
        objects: &[DerivationAddress],
        field: &str,
        rules: &[DerivationRule],
        written: &Value,
    ) -> bool {
        objects.iter().all(|object| {
            let mut values = rules.iter().filter_map(|rule| self.tables[rule].at(object));
            let value = values.next();
            value.is_some_and(|value| Default::Value(supplied(field, value)).is(written))
        })
    }

    /// The row from which this one takes a field that it does not write: a time signature from the
    /// row about it for the next wider scope that writes the field, a figure from its figured bass, the accidental of an ornament
    /// from the ornament, and a component of a note from the note (presentation, Section 3.1).
    fn above(&self, style: AppearanceRow<'_>, field: &str) -> Option<String> {
        use AppearanceRow::*;
        let appearance = self.input.document.appearance.as_ref()?;
        let (table, row) = match style {
            TimeFormStyle(style) => {
                let rows = self.signature(style)?.rows(self.input, Some(&style.of));
                let writes = |row: &usize| {
                    let path = format!("/appearance/time_form/{row}/{field}");
                    self.written.pointer(&path).is_some()
                };
                let rows = rows.into_iter().map(|(row, _)| row);
                ("time_form", rows.skip(1).find(writes)?)
            }
            BassFigureStyle(style) if field == "placement" => {
                let mut rows = appearance.direction.iter().flatten();
                ("direction", rows.position(|row| row.of == style.of)?)
            }
            OrnamentAccidentalStyle(style) if field == "placement" => {
                let mut rows = appearance.mark.iter().flatten();
                let row = rows.position(|row| row.of == style.of && row.mark == style.mark)?;
                ("mark", row)
            }
            EventStyle(_) => return None,
            _ if matches!(field, "color" | "size") => {
                let note = self.note(style)?;
                let mut rows = self.input.named_styles::<self::EventStyle>(note);
                ("event", rows.next()?.0)
            }
            _ => return None,
        };
        Some(format!("/appearance/{table}/{row}"))
    }

    /// The time signature that a row is about.
    fn signature(&self, style: &'a TimeFormStyle) -> Option<TimeSignature<'a>> {
        let (document, index) = (self.input.document, self.input.index());
        let measure = &document.music.measures[index.measure_ordinal(&style.of)?];
        let scopes = time_signatures::wider(document, index, style.scope.as_deref());
        time_signatures::written(measure, scopes)
    }

    /// The note or rest of which a row styles a component, or the whole.
    fn note<'r>(&self, style: AppearanceRow<'r>) -> Option<&'r str> {
        use AppearanceRow::*;
        match style {
            StemStyle(_) | BeamStyle(_) | HookStyle(_) | AccidentalStyle(_) | NoteheadStyle(_)
            | RestStyle(_) | DotStyle(_) | EventStyle(_) => style.of(),
            // The item of the voice declared first.
            SharedStemStyle(row) => {
                let voice = |name: &&String| self.input.index().written_position(name)?.voice;
                row.items.iter().min_by_key(voice).map(String::as_str)
            }
            _ => None,
        }
    }

    /// The default that the specification states for a field of `appearance` without a rule.
    fn stated(&mut self, style: AppearanceRow<'_>, field: &str) -> Option<Default> {
        let index = self.input.index();
        let object = || Some(index.name(style.of()?)?.pointer());
        let value = match (field, style) {
            ("font/style" | "font/weight", _) => json!("normal"),
            ("font/size", _) => json!("medium"),
            ("alignment", AppearanceRow::RouteSignStyle(_)) => {
                let at = self.written.pointer(&object()?)?["at"].as_str()?;
                let at = index.cut(at)?;
                let end = at.offset == index.measures()[at.measure].length;
                json!(if end { "right" } else { "left" })
            }
            ("alignment", _) => json!("left"),
            ("size", _) => {
                let note = Head::named(index, self.note(style)?)?;
                let small = note.head.cue || note.item.grace.is_some();
                json!(if small {
                    NotationSize::Cue
                } else {
                    NotationSize::Full
                })
            }
            ("line_type", _) if object()?.starts_with("/music/spans/line/") => json!("solid"),
            ("smufl", _) => json!(default_glyph(style, self.input, &mut self.sides)?),
            ("text", AppearanceRow::MeasureStyle(row)) => {
                let i = index.measure_ordinal(&row.of)?;
                let label = basic::label(self.input.document, index, i);
                return Some(Default::Text(plain(label)));
            }
            ("text", AppearanceRow::SpanStyle(_)) => {
                let object = self.written.pointer(&object()?)?;
                let SpanLabel::Glyph(name) = span_label("octave_line", object["sign"].as_str())?
                else {
                    return None;
                };
                return Some(Default::Text(PrintRun::Glyph(printed_glyph(name)?)));
            }
            ("text", AppearanceRow::TupletStyle(row)) => {
                let tuplet = styled(self.input, style)?.remove(0).pointer;
                let ratio = self.written.pointer(&tuplet)?["tuplet"].as_str()?;
                let whole = row.number.as_deref() == Some("ratio");
                let number = if whole {
                    ratio
                } else {
                    ratio.split(':').next()?
                };
                return Some(Default::Text(plain(number)));
            }
            _ => return None,
        };
        Some(Default::Value(value))
    }
}

/// Where the rules give the values of the objects that a row styles: one object, except that the
/// endings of several repeats may begin at the same measure.
fn styled(input: &Inputs<'_>, row: AppearanceRow<'_>) -> Option<Vec<DerivationAddress>> {
    use AppearanceRow::*;
    let index = input.index();
    let named = |name: &str| Some(index.name(name)?.pointer());
    let mut subpart = None;
    let pointer = match row {
        EndingStyle(row) => {
            let first = index.measure_ordinal(&row.of)?;
            let repeats = input.routes().repeats().iter();
            let endings = repeats.flat_map(|repeat| {
                let endings = repeat.endings.iter().enumerate();
                let endings = endings.filter(|(_, ending)| ending.first == first);
                endings.map(|(i, _)| DerivationAddress {
                    pointer: format!("{}/endings/{i}", repeat.pointer),
                    name: None,
                    subpart: None,
                })
            });
            return Some(endings.collect());
        }
        SharedStemStyle(row) => named(&row.items[0])?,
        TieStyle(row) => {
            let ties = input.document.music.spans.as_ref()?.tie.as_ref()?;
            let i = ties
                .iter()
                .position(|tie| tie.from == row.of && tie.to == row.to)?;
            format!("/music/spans/tie/{i}")
        }
        RepeatStyle(row) => {
            let ends = [&row.of, &row.end].map(|name| index.measure_ordinal(name));
            let repeats = input.routes().repeats().iter();
            repeats
                .filter(|repeat| [Some(repeat.first), Some(repeat.last)] == ends)
                .map(|repeat| repeat.pointer.clone())
                .next()?
        }
        TupletStyle(row) => {
            // The items of a tuplet lie inside it: /music/measures/0/voices/v/0/items/1.
            let depth = row.depth as usize;
            subpart = Some(DerivationSubpart::Tuplet { depth });
            let head = named(&row.of)?;
            let steps: Vec<_> = head.split('/').take(7 + 2 * (depth - 1)).collect();
            steps.join("/")
        }
        HookStyle(row) => {
            subpart = Some(DerivationSubpart::BeamHook { level: row.level });
            named(&row.of)?
        }
        OrnamentAccidentalStyle(row) => {
            subpart = Some(DerivationSubpart::Mark {
                mark: row.mark,
                entry: None,
                side: None,
            });
            named(&row.of)?
        }
        MarkStyle(row) => {
            subpart = Some(DerivationSubpart::Mark {
                mark: row.mark,
                entry: None,
                // The side of a fermata belongs to its address.
                side: row.placement.filter(|_| row.mark == MarkKind::Fermata),
            });
            named(&row.of)?
        }
        OtherArticulationStyle(row) => {
            subpart = Some(DerivationSubpart::Mark {
                mark: MarkKind::OtherArticulation,
                entry: Some(row.entry as usize),
                side: None,
            });
            named(&row.of)?
        }
        row => named(row.of()?)?,
    };
    Some(vec![DerivationAddress {
        pointer,
        name: None,
        subpart,
    }])
}

/// The value of one field in a value of a rule, with names for addresses.
fn supplied(field: &str, value: &Value) -> Value {
    match value {
        Value::Object(row) if row.contains_key("pointer") => {
            row.get("name").cloned().unwrap_or_default()
        }
        // A rule for several fields leaves out a chord-symbol style that is written nowhere.
        Value::Object(row) => row.get(field).cloned().unwrap_or_else(|| {
            let mut styles = harmony::STYLE_FIELDS.iter();
            let style = styles.find(|(name, ..)| *name == field);
            style.map_or(Value::Null, |(_, default, _)| (*default).into())
        }),
        Value::Array(rows) => rows.iter().map(|row| supplied(field, row)).collect(),
        scalar => scalar.clone(),
    }
}

/// The text printed for a record of the music without `text`.
fn default_text(path: &str, record: &Value) -> Option<PrintRun> {
    let kind = path.split('/').skip(1);
    let kind: Vec<_> = kind.filter(|step| step.parse::<usize>().is_err()).collect();
    let text = |field: &str| record[field].as_str();
    Some(match kind[..] {
        ["music", "parts", "name"] => plain(text("value")?),
        // An optional jump has no default.
        ["music", "routes", "jump"] if record["optional"] != true => {
            plain(jump_label(text("to")?)?)
        }
        ["music", "routes", "repeat", "endings"] => {
            let times = record["times"].as_array()?.iter();
            plain(ending_label(times))
        }
        _ => return None,
    })
}

fn plain(text: impl Into<String>) -> PrintRun {
    PrintRun::Text {
        text: text.into(),
        emphasis: Emphasis::Plain,
    }
}

/// Whether a written text consists of this run, or of its placeholder. An empty run is no text.
fn is_run(written: &Value, run: &PrintRun) -> bool {
    let empty = matches!(run, PrintRun::Text { text, .. } if text.is_empty());
    let text = written
        .as_str()
        .and_then(|text| PrintedText::parse(text).ok());
    text.is_some_and(|text| match text.runs() {
        [] => empty,
        _ if empty => false,
        [written] => text.is_auto() || written == run,
        _ => false,
    })
}

/// The rows of a key signature, time signature or barline that say the same as the next wider scope
/// that has one at the same cut, and nothing else. `dropped`: the fields that go anyway.
fn repeated_rows(
    input: &Inputs<'_>,
    written: &Value,
    dropped: &[(String, &[DerivationRule])],
) -> Vec<String> {
    let (document, index) = (input.document, input.index());
    let ordinary = |scope: &&str| {
        let kind = index.name(scope).map(|name| name.kind);
        matches!(kind, Some(RecordKind::Part | RecordKind::Staff))
    };
    // A row about the wider time signature that stays would then be about this one too.
    let dropped: BTreeSet<_> = dropped.iter().map(|(path, _)| path.as_str()).collect();
    let forms = written["appearance"]["time_form"].as_array();
    let forms = forms.into_iter().flatten().enumerate().filter(|(i, row)| {
        let stays = |path: &str, value: &Value| match value.as_object() {
            Some(fields) if path == "font" => {
                let mut fields = fields.keys().map(|field| format!("font/{field}"));
                fields
                    .any(|field| !dropped.contains(&*format!("/appearance/time_form/{i}/{field}")))
            }
            _ => !dropped.contains(&*format!("/appearance/time_form/{i}/{path}")),
        };
        let mut fields = row.as_object().expect("a row").iter();
        fields.any(|(field, value)| !matches!(&**field, "of" | "scope") && stays(field, value))
    });
    let forms: BTreeSet<_> = forms
        .map(|(_, row)| (row["of"].as_str(), row["scope"].as_str()))
        .collect();
    let styled: Vec<_> = document
        .appearance
        .iter()
        .flat_map(|appearance| appearance.key.iter().flatten())
        .map(|row| (index.cut(&row.of).map(Into::into), row.scope.as_deref()))
        .collect();
    let mut repeated = Vec::new();
    for (m, measure) in document.music.measures.iter().enumerate() {
        let keys = measure
            .context
            .iter()
            .flat_map(|row| row.key.iter().flatten());
        let keys = keys.map(|row| {
            let at = index.cut_in_measure(m, row.at.as_deref());
            let scope = row.scope.as_deref();
            let alone = !styled.contains(&(Some(at), scope));
            (at, scope, json!(row.key), alone)
        });
        let start = index.cut_in_measure(m, None);
        let times = measure
            .context
            .iter()
            .flat_map(|row| row.time.iter().flatten());
        let times = times.map(|row| (start, Some(row.scope.as_str()), json!(row.time), true));
        let times = times.chain(
            measure
                .time
                .iter()
                .map(|time| (start, None, json!(time), false)),
        );
        let barlines = measure.barlines.iter().flatten().map(|row| {
            let at = index.cut_in_measure(m, row.at.as_deref().or(Some("end")));
            let alone = row.id.is_none() && row.marks.is_none();
            (at, row.scope.as_deref(), json!(row.style), alone)
        });
        for (table, rows) in [
            ("context/key", keys.collect::<Vec<_>>()),
            ("context/time", times.collect()),
            ("barlines", barlines.collect()),
        ] {
            for (i, (at, scope, value, alone)) in rows.iter().enumerate() {
                let Some(scope) = scope.filter(ordinary).filter(|_| *alone) else {
                    continue;
                };
                let scopes = time_signatures::wider(document, index, Some(scope)).split_off(1);
                let same = scopes.iter().enumerate().find_map(|(n, &scope)| {
                    let mut rows = rows.iter();
                    Some((n, rows.find(|row| row.0 == *at && row.1 == scope)?))
                });
                let Some((n, same)) = same else { continue };
                let of = measure.id.as_deref();
                let styled = table == "context/time"
                    && scopes[..=n]
                        .iter()
                        .any(|&scope| forms.contains(&(of, scope)));
                if same.2 == *value && !styled {
                    repeated.push(format!("/music/measures/{m}/{table}/{i}"));
                }
            }
        }
    }
    repeated
}

/// Removes fields and rows, and what is empty then.
fn remove_all<'a>(document: &mut Value, fields: impl Iterator<Item = &'a str>, rows: Vec<String>) {
    let place = |path: &str| {
        let (list, i) = path.rsplit_once('/').expect("the pointer of a row");
        (
            list.to_owned(),
            i.parse::<usize>().expect("the index of a row"),
        )
    };
    let mut rows: BTreeSet<_> = rows.iter().map(|path| place(path)).collect();
    let mut touched = BTreeSet::new();
    for path in fields {
        remove(document, path);
        if path.starts_with("/appearance/") {
            let row: Vec<_> = path.split('/').take(4).collect();
            touched.insert(row.join("/"));
        }
    }
    for path in touched {
        let (list, i) = place(&path);
        let table = list.rsplit('/').next().expect("the name of a table");
        let row = document.pointer(&path).and_then(Value::as_object);
        let row = row.expect("a row of appearance");
        let empty = if address_is_content(table) {
            row.keys().all(|field| field == "of")
        } else {
            only_address(table, row.keys().map(String::as_str))
        };
        if empty {
            rows.insert((list, i));
        }
    }
    for (list, i) in rows.into_iter().rev() {
        remove(document, &format!("{list}/{i}"));
    }
}

/// Removes a member of an object or array, and an optional field that is empty then.
fn remove(document: &mut Value, path: &str) {
    let (owner, member) = path.rsplit_once('/').expect("the pointer of a member");
    let empty = match document.pointer_mut(owner) {
        Some(Value::Object(fields)) => {
            fields.shift_remove(member);
            fields.is_empty()
        }
        Some(Value::Array(rows)) => {
            rows.remove(member.parse().expect("the index of a row"));
            rows.is_empty()
        }
        _ => unreachable!("an object or array has members"),
    };
    let field = owner.rsplit_once('/');
    if empty
        && field.is_some_and(|(owner, _)| document.pointer(owner).is_some_and(Value::is_object))
    {
        remove(document, owner);
    }
}

/// `after` without the names that a record of `before` refers to and none of `after`, as far as
/// they were `made` by the program. Parts, staves and voices keep their names.
pub fn drop_lost_names(before: &Score, after: Score, made: impl Fn(&str) -> bool) -> Score {
    let mut lost = references(before);
    for name in references(&after) {
        lost.remove(&name);
    }
    lost.retain(|name| made(name));
    if lost.is_empty() {
        return after;
    }
    let mut document = serde_json::to_value(after.document()).expect("a checked score serializes");
    let music = document["music"].as_object_mut().expect("the music");
    for (_, records) in music.iter_mut().filter(|(field, _)| *field != "parts") {
        remove_names(records, &lost);
    }
    if let Some(texts) = document.get_mut("page_texts") {
        remove_names(texts, &lost);
    }
    let document = serde_json::from_value(document).expect("records without names");
    crate::check(document).expect("no record refers to the names")
}

fn references(score: &Score) -> BTreeSet<String> {
    let mut ctx = Context::new(Source::default());
    ctx.read_again(serde_json::to_value(score.document()).expect("a checked score serializes"));
    let mut names: BTreeSet<_> = ctx.references.into_iter().map(|row| row.name).collect();
    // What a print segment may name depends on its span, so it is resolved with the span.
    if let Some(appearance) = &score.document().appearance {
        let spans = appearance.span.iter().flatten().map(|row| &row.segments);
        let ties = appearance.tie.iter().flatten().map(|row| &row.segments);
        let segments = spans.chain(ties).flatten().flatten();
        names.extend(segments.filter_map(|row| Some(row.at.split('@').next()?.to_owned())));
    }
    names
}

fn remove_names(value: &mut Value, names: &BTreeSet<String>) {
    match value {
        Value::Object(row) => {
            let name = row.get("id").and_then(Value::as_str);
            if name.is_some_and(|name| names.contains(name)) {
                row.shift_remove("id");
            }
            row.values_mut()
                .for_each(|value| remove_names(value, names));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|value| remove_names(value, names)),
        _ => {}
    }
}
