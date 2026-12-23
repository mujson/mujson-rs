//! Leaves out written values that the derivation rules give anyway (canonical, Section 1).
use crate::appearance::{address_is_content, only_address};
use crate::codes::NONCANONICAL_INPUT;
use crate::decode::Context;
use crate::derivations::Inputs;
use crate::input::Source;
use crate::interop::SourcePaths;
use crate::printed_text::{ending_label, printed_glyph, Emphasis, PrintRun, PrintedText};
use crate::schema::{AppearanceRow, Document, MarkKind};
use crate::{
    authored, harmony, DerivationAddress, DerivationRule, DerivationSubpart, Prediction, Rational,
    Score,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const STANDARD: &str = "standard/1";

/// The result of [`drop_derived`].
#[derive(Debug)]
pub struct Dropped {
    /// The score without the values that were left out.
    pub score: Score,
    /// How many written values were left out.
    pub count: usize,
    /// How many written values equal their derived value and were kept, because another value of
    /// the score depends on them or on one near them.
    pub kept: usize,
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

/// Leave out every written value with a relative default (core, Section 3.2) that equals the
/// value the rules give without it. A row of `appearance` that keeps only its address goes too,
/// but one of `shared_stem` stays: its `items` make the shared stem.
///
/// The effective value of every field and the result of every rule are the same as before, and so
/// is the content in every reading. A value that another one depends on is kept, and where the
/// one cannot be told exactly, those around it ([`Dropped::kept`]). Names stay, also those that
/// nothing refers to any more. The result does not depend on the order of the rows in the file,
/// and a second call changes nothing.
///
/// The values that were left out follow the rules again when the score is edited.
///
/// These relative defaults always stay, also when they equal what holds without them:
///
/// - `times` and the `of` beside it, which choose what is played: without them a record counts on
///   every pass of every reading, and the list that the rules give is that of the printed one;
/// - in `appearance`: `font`, inherited field by field; `alignment` except that of a page text;
///   `line_type` except that of a position line, `dash_length` and `space_length`, for which the
///   convention of the renderer applies; `color` and `size`; the stacking pins `order`; and the
///   side of a fermata, which belongs to the address of its row.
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
    let document = serde_json::to_value(score.document()).expect("a checked score serializes");
    let candidates = candidates(score, &document);
    // Some rules read what is written, not what is effective, so leaving out all candidates may
    // change a value. Then the values needed to restore it are put back, until all are as before.
    // Each round puts back at least one.
    let mut dropped: BTreeSet<usize> = (0..candidates.len()).collect();
    while !dropped.is_empty() {
        let paths = dropped.iter().map(|&i| candidates[i].path.as_str());
        let edited = without(&document, paths);
        let needed = match check(&edited) {
            Ok((result, paths)) => match changed(score, &result, &paths) {
                Some((rule, places)) => needed(&candidates, &dropped, Some(rule), &places),
                None => {
                    return Ok(Dropped {
                        score: result,
                        count: dropped.len(),
                        kept: candidates.len() - dropped.len(),
                    })
                }
            },
            Err(places) => {
                let places = places.iter().map(|at| styled_object(score, &edited, at));
                needed(&candidates, &dropped, None, &places.collect())
            }
        };
        if needed.is_empty() {
            break;
        }
        dropped.retain(|i| !needed.contains(i));
    }
    Ok(Dropped {
        score: crate::check(score.document().clone()).expect("a checked score"),
        count: 0,
        kept: candidates.len(),
    })
}

/// A written value that equals its derived value.
struct Candidate {
    /// The pointer of the field.
    path: String,
    /// The pointers of the objects that have the value, and the rule that gives it, if one does.
    places: Vec<String>,
    rule: Option<DerivationRule>,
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

fn candidates(score: &Score, document: &Value) -> Vec<Candidate> {
    let mut ctx = Context::new(Source::default());
    ctx.relative_defaults = Some(Vec::new());
    ctx.read_again(document.clone());
    let fields = ctx.relative_defaults.unwrap_or_default();

    let input = Inputs::new(score);
    let used: BTreeSet<_> = fields.iter().flat_map(|&(_, rules)| rules).collect();
    let tables: BTreeMap<_, _> = used
        .into_iter()
        .map(|&rule| (rule, Table::new(score.derive(rule))))
        .collect();

    let equal = fields.into_iter().filter_map(|(path, rules)| {
        let (record, field) = path.rsplit_once('/').expect("the pointer of a field");
        let written = document.pointer(&path).expect("a written field");
        let style = appearance_row(score.document(), record);
        let objects = match style {
            Some(row) => styled(&input, row)?,
            None => vec![DerivationAddress {
                pointer: record.into(),
                name: None,
                subpart: None,
            }],
        };
        // Each rule of a field gives the value of other objects.
        let rule = rules.iter().copied().find(|rule| {
            let table = &tables[rule];
            objects.iter().any(|object| table.at(object).is_some())
        });
        let equal = objects.iter().all(|object| {
            if rules.is_empty() {
                let value = document.pointer(&object.pointer);
                let default = value.zip(document.pointer(record));
                let default = default.and_then(|(value, row)| stated(&object.pointer, value, row));
                return default.is_some_and(|default| is_run(written, &default));
            }
            let value = rule.and_then(|rule| tables[&rule].at(object));
            value.is_some_and(|value| {
                let inherited = style.and_then(|row| inherited(score.document(), row));
                same(
                    written,
                    &inherited.unwrap_or_else(|| supplied(field, value)),
                )
            })
        });
        let places = objects.into_iter().map(|object| object.pointer).collect();
        equal.then_some(Candidate { path, places, rule })
    });
    equal.collect()
}

fn appearance_row<'a>(document: &'a Document, path: &str) -> Option<AppearanceRow<'a>> {
    let mut path = path.strip_prefix("/appearance/")?.split('/');
    let (table, row) = (path.next()?, path.next()?.parse().ok()?);
    document.appearance.as_ref()?.row(table, row)
}

/// Where the rules give the values of the objects that a row styles: one object, except that the
/// endings of several repeats may begin at the same measure.
fn styled(input: &Inputs<'_>, row: AppearanceRow<'_>) -> Option<Vec<DerivationAddress>> {
    use AppearanceRow::*;
    let index = input.index();
    let named = |name: &str| Some(index.name(name)?.pointer.clone());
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

/// The value that a row takes from another row before a rule gives it: a figure from its figured
/// bass, an auxiliary accidental from its ornament, and the time signature of one part from that of
/// the score.
fn inherited(document: &Document, row: AppearanceRow<'_>) -> Option<Value> {
    let appearance = document.appearance.as_ref()?;
    match row {
        AppearanceRow::BassFigureStyle(row) => {
            let mut rows = appearance.direction.iter().flatten();
            let side = rows.find(|whole| whole.of == row.of)?.placement?;
            Some(serde_json::json!(side))
        }
        AppearanceRow::OrnamentAccidentalStyle(row) => {
            let mut rows = appearance.mark.iter().flatten();
            let ornament = rows.find(|mark| mark.of == row.of && mark.mark == row.mark)?;
            Some(serde_json::json!(ornament.placement?))
        }
        AppearanceRow::TimeFormStyle(row) if row.scope.is_some() => {
            let mut rows = appearance.time_form.iter().flatten();
            let score = rows.find(|score| score.scope.is_none() && score.of == row.of)?;
            Some(serde_json::json!(score.form.as_ref()?))
        }
        _ => None,
    }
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

fn same(written: &Value, derived: &Value) -> bool {
    match (written, derived) {
        // The number of a measure is printed as its text.
        (Value::String(_), Value::Number(number)) => is_run(written, &plain(number.to_string())),
        (Value::String(a), Value::String(b)) if a != b => {
            let rational = |text: &str| text.parse::<Rational>().ok();
            rational(a).is_some_and(|a| Some(a) == rational(b))
        }
        _ => written == derived,
    }
}

/// The default that the specification states for a field without a rule, as one run of printed
/// text: what `${auto}` inserts in a text (core, Section 3.10), and the stroke of a position line.
fn stated(path: &str, object: &Value, record: &Value) -> Option<PrintRun> {
    let kind = path.split('/').skip(1);
    let kind: Vec<_> = kind.filter(|step| step.parse::<usize>().is_err()).collect();
    let text = |field: &str| object[field].as_str();
    Some(match kind[..] {
        ["music", "parts", "name"] => plain(text("value")?),
        // An optional jump has no default.
        ["music", "routes", "jump"] if object["optional"] != true => {
            plain(if text("to")? == "start" {
                "D.C."
            } else {
                "Fine"
            })
        }
        ["music", "routes", "repeat", "endings"] => {
            let times = object["times"].as_array()?.iter();
            plain(ending_label(times))
        }
        // The signs of presentation, Section 6.3.
        ["music", "spans", "octave_line"] => PrintRun::Glyph(printed_glyph(match text("sign")? {
            "8va" => "ottavaAlta",
            "8vb" => "ottavaBassaVb",
            "15ma" => "quindicesimaAlta",
            "15mb" => "quindicesimaBassaMb",
            "22ma" => "ventiduesimaAlta",
            _ => "ventiduesimaBassaMb",
        })?),
        ["music", "spans", "line"] => plain("solid"),
        _ => {
            let ratio = text("tuplet")?;
            let whole = record["number"] == "ratio";
            plain(if whole {
                ratio
            } else {
                ratio.split(':').next()?
            })
        }
    })
}

fn plain(text: impl Into<String>) -> PrintRun {
    PrintRun::Text {
        text: text.into(),
        emphasis: Emphasis::Plain,
    }
}

/// Whether a written text consists of this run.
fn is_run(written: &Value, run: &PrintRun) -> bool {
    let text = written
        .as_str()
        .and_then(|text| PrintedText::parse(text).ok());
    text.is_some_and(|text| text.runs() == std::slice::from_ref(run))
}

/// The document without some fields, and without what is empty then.
fn without<'a>(document: &Value, fields: impl Iterator<Item = &'a str>) -> Value {
    fn object<'v>(document: &'v mut Value, path: &str) -> &'v mut Map<String, Value> {
        let record = document.pointer_mut(path).and_then(Value::as_object_mut);
        record.expect("the record of a written field")
    }
    let mut document = document.clone();
    let mut rows = BTreeMap::<String, BTreeSet<usize>>::new();
    for path in fields {
        let (record, field) = path.rsplit_once('/').expect("the pointer of a field");
        object(&mut document, record).shift_remove(field);
        let Some(row) = record.strip_prefix("/appearance/") else {
            continue;
        };
        let mut steps = row.split('/');
        let (table, row) = (steps.next().unwrap(), steps.next().unwrap());
        if steps.next().is_some() && object(&mut document, record).is_empty() {
            let (owner, field) = record.rsplit_once('/').unwrap();
            object(&mut document, owner).shift_remove(field);
        }
        let row = row.parse().expect("the index of a row");
        rows.entry(table.to_owned()).or_default().insert(row);
    }
    for (table, rows) in rows {
        let appearance = object(&mut document, "/appearance");
        let list = appearance[&table].as_array_mut().expect("a table");
        for i in rows.into_iter().rev() {
            let row = list[i].as_object().expect("a row");
            let empty = if address_is_content(&table) {
                row.keys().all(|field| field == "of")
            } else {
                only_address(&table, row)
            };
            if empty {
                list.remove(i);
            }
        }
        if list.is_empty() {
            appearance.shift_remove(&table);
        }
    }
    if document["appearance"]
        .as_object()
        .is_some_and(Map::is_empty)
    {
        object(&mut document, "").shift_remove("appearance");
    }
    document
}

/// Checks the edited document. Errors are the places where it is refused, or where the canonical
/// form would write another value.
fn check(document: &Value) -> Result<(Score, SourcePaths), Vec<String>> {
    let document = serde_json::from_value(document.clone()).expect("a document without fields");
    match authored::check_with_rewritings(document) {
        Err(refusal) => Err(refusal
            .diagnostics
            .into_iter()
            .map(|row| row.pointer)
            .collect()),
        Ok((read, paths)) => {
            let orders = ["record_order", "field_order"];
            let rewritten: Vec<_> = read
                .notices
                .into_iter()
                .filter(|row| row.code == NONCANONICAL_INPUT && !orders.contains(&row.kind))
                .map(|row| row.pointer)
                .collect();
            if rewritten.is_empty() {
                Ok((read.score, paths))
            } else {
                Err(rewritten)
            }
        }
    }
}

/// The first rule whose values changed, and where. `ALL` lists a rule after those it reads, so
/// the other changes may follow from these.
fn changed(
    before: &Score,
    after: &Score,
    paths: &SourcePaths,
) -> Option<(DerivationRule, BTreeSet<String>)> {
    fn restore(value: &mut Value, paths: &SourcePaths) {
        match value {
            Value::Object(row) => {
                if let Some(Value::String(pointer)) = row.get_mut("pointer") {
                    *pointer = paths.original(pointer);
                }
                row.values_mut().for_each(|value| restore(value, paths));
            }
            Value::Array(rows) => rows.iter_mut().for_each(|value| restore(value, paths)),
            _ => {}
        }
    }
    DerivationRule::ALL.iter().find_map(|&rule| {
        let (old, mut new) = (before.derive(rule), after.derive(rule));
        if old == new {
            return None;
        }
        for row in &mut new {
            row.address.pointer = paths.original(&row.address.pointer);
            restore(&mut row.value, paths);
        }
        let (old, new) = (Table::new(old).0, Table::new(new).0);
        let places: BTreeSet<_> = old
            .keys()
            .chain(new.keys())
            .filter(|&at| old.get(at) != new.get(at))
            .cloned()
            .collect();
        (!places.is_empty()).then_some((rule, places))
    })
}

/// The object that a row of the edited document styles, for a place in such a row; any other
/// place as it is, since only rows of `appearance` are left out.
fn styled_object(score: &Score, edited: &Value, at: &str) -> String {
    let row = at.strip_prefix("/appearance/").and_then(|path| {
        let mut path = path.split('/');
        edited["appearance"]
            .get(path.next()?)?
            .get(path.next()?.parse::<usize>().ok()?)
    });
    let Some(row) = row else { return at.into() };
    let name = [&row["of"], &row["items"][0], &row["parts"][0]]
        .into_iter()
        .find_map(Value::as_str)
        .and_then(|name| score.index().name(name.split('@').next()?));
    name.map_or_else(String::new, |name| name.pointer.clone())
}

/// The values left out that a change needs: those that the changed rule gives at the changed
/// places, or else those of the nearest record around each place.
fn needed(
    candidates: &[Candidate],
    dropped: &BTreeSet<usize>,
    rule: Option<DerivationRule>,
    changed: &BTreeSet<String>,
) -> BTreeSet<usize> {
    let mut places = BTreeMap::<&str, Vec<usize>>::new();
    for &i in dropped {
        for place in &candidates[i].places {
            places.entry(place).or_default().push(i);
        }
    }
    let own: BTreeSet<_> = changed
        .iter()
        .filter_map(|at| places.get(at.as_str()))
        .flatten()
        .copied()
        .filter(|&i| rule.is_some() && candidates[i].rule == rule)
        .collect();
    if !own.is_empty() {
        return own;
    }
    let mut result = BTreeSet::new();
    for place in changed {
        let mut around = place.as_str();
        loop {
            let prefix = format!("{around}/");
            let inside = places
                .range(prefix.as_str()..)
                .take_while(|(at, _)| at.starts_with(&prefix))
                .map(|(_, rows)| rows);
            let found: Vec<_> = places
                .get(around)
                .into_iter()
                .chain(inside)
                .flatten()
                .collect();
            if !found.is_empty() {
                result.extend(found);
                break;
            }
            match around.rsplit_once('/') {
                Some((parent, _)) => around = parent,
                None => break,
            }
        }
    }
    result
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
