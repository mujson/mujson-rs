//! What a content reader finds in a score, in the form that the README of the suite describes
//! for `content`.
//!
//! Taken from the public results of the crate: the verdict, the values of the derivation
//! rules, repeats, ossias, the visits, and which heads a visit selects. Computed here, from
//! these results and the text of core.md: durations of tuplets and of spaces that the
//! canonical form merges or drops, which selected heads are silent, and everything in `sung`
//! (ties, extenders and singers in the printed reading).
use mujson_core::{
    written_value_beam_levels, written_value_duration, DerivationRule, Pitch, Rational,
    ReadingView, RepeatKind, Score,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Failure = String;
/// The passes that each syllable is sung on, by its pointer; `None` is every pass.
type LyricPasses = HashMap<String, Option<BTreeSet<u64>>>;
type ExtenderEnds = HashMap<String, (usize, Rational)>;
type Result<T> = std::result::Result<T, Failure>;

/// The prefix of the names given to unnamed rows, so that rows can be found again after the
/// canonical writer has sorted them.
const TAG: &str = "zq-observer-";

fn child(parent: &str, key: impl std::fmt::Display) -> String {
    format!(
        "{parent}/{}",
        key.to_string().replace('~', "~0").replace('/', "~1")
    )
}

fn rows<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    value
        .pointer(path)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn add(a: Rational, b: Rational) -> Result<Rational> {
    a.checked_add(b).map_err(str::to_owned)
}

fn sub(a: Rational, b: Rational) -> Result<Rational> {
    a.checked_sub(b).map_err(str::to_owned)
}

fn mul(a: Rational, b: Rational) -> Result<Rational> {
    a.checked_mul(b).map_err(str::to_owned)
}

fn nominal(meter: &Value) -> Result<Rational> {
    let meter = mujson_core::Meter::parse(meter.as_str().unwrap_or_default())?;
    meter.nominal_length().ok_or_else(|| "free time".to_owned())
}

fn rational(value: &Value) -> Result<Rational> {
    value
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("not a rational: {value}"))
}

/// The measure index in an address `/music/measures/N`.
fn measure_of(address: &Value) -> Result<usize> {
    address["pointer"]
        .as_str()
        .and_then(|p| {
            p.strip_prefix("/music/measures/")?
                .split('/')
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| format!("not a measure address: {address}"))
}

/// The unnamed rows of the tables the canonical writer sorts, with their input pointers.
fn tag(document: &mut Value) -> Vec<(String, Value)> {
    let mut named = Vec::new();
    let mut count = 0;
    let mut table = |document: &mut Value, path: String| {
        let Some(list) = document.pointer_mut(&path).and_then(Value::as_array_mut) else {
            return;
        };
        for (i, row) in list.iter_mut().enumerate() {
            let written = row.clone();
            let name = match text(row, "id") {
                Some(name) => name.to_owned(),
                None => {
                    count += 1;
                    let name = format!("{TAG}{count}");
                    row.as_object_mut()
                        .unwrap()
                        .insert("id".into(), json!(name));
                    name
                }
            };
            named.push((name, json!({"at": child(&path, i), "row": written})));
        }
    };
    for i in 0..rows(document, "/music/parts").len() {
        table(document, format!("/music/parts/{i}/ossia"));
    }
    for i in 0..rows(document, "/music/measures").len() {
        for kind in [
            "rehearsal",
            "harmony",
            "figured_bass",
            "dynamic",
            "text",
            "tempo",
        ] {
            table(document, format!("/music/measures/{i}/directions/{kind}"));
        }
    }
    for path in [
        "/music/spans/hairpin",
        "/music/omissions",
        "/music/routes/repeat",
    ] {
        table(document, path.into());
    }
    named
}

/// One head of the input, in the voice item list of the core.
struct Head {
    /// Pointer in the input, and in the canonical document.
    at: String,
    canonical: String,
    name: Option<String>,
    staff: Option<String>,
    note: String,
    cue: bool,
}

/// The MIDI number of a pitch, or the name of an instrument.
type Key<'a> = std::result::Result<i32, &'a str>;

impl Head {
    /// Heads with one key are one sound (core, Section 1.3); none for a rest.
    fn key(&self) -> Option<Key<'_>> {
        let pitch = Pitch::parse(&self.note).map(Pitch::midi);
        (self.note != "rest").then(|| pitch.ok_or(self.note.as_str()))
    }
}

/// One note, rest, chord or grace.
struct Item {
    measure: usize,
    voice: String,
    /// The index in the depth-first item list of the voice, as `ReadingView` counts.
    index: usize,
    at: String,
    canonical: String,
    onset: Rational,
    end: Rational,
    /// The order of attacks at one moment (core, Section 10.3): tail graces, before-graces, main.
    order: i64,
    host: Option<usize>,
    silent: bool,
    kind: String,
    dots: u8,
    heads: Vec<Head>,
}

impl Item {
    fn rest(&self) -> bool {
        self.heads[0].note == "rest"
    }
}

struct Walk<'a> {
    durations: &'a HashMap<String, Value>,
    onsets: &'a HashMap<String, Value>,
    measure: usize,
    voice: String,
    count: usize,
    items: Vec<Item>,
    /// The values of the list `items`.
    out: Vec<Value>,
}

impl Walk<'_> {
    fn heads(input: &Value, at: &str, canonical_row: &Value, canonical: &str) -> Vec<Head> {
        let singles = [input.clone()];
        let list = input["chord"]
            .as_array()
            .map_or(&singles[..], Vec::as_slice);
        list.iter()
            .enumerate()
            .map(|(i, head)| Head {
                at: if input.get("chord").is_some() {
                    child(&child(at, "chord"), i)
                } else {
                    at.into()
                },
                canonical: if canonical_row.get("chord").is_some() {
                    child(&child(canonical, "chord"), i)
                } else {
                    canonical.into()
                },
                name: text(head, "id").map(str::to_owned),
                staff: text(head, "staff").map(str::to_owned),
                note: text(head, "note").unwrap_or_default().to_owned(),
                cue: head["cue"] == true,
            })
            .collect()
    }

    /// Walks an item list of the input next to the same list of the canonical document, in
    /// which runs of spaces are one space and a run at the end of a voice is missing.
    fn list(
        &mut self,
        input: &[Value],
        at: &str,
        canonical: &[Value],
        canonical_at: &str,
        mut cursor: Rational,
        scale: Rational,
    ) -> Result<Rational> {
        let mut rest = canonical.iter().enumerate().peekable();
        let mut in_space = false;
        for (i, row) in input.iter().enumerate() {
            let here = child(at, i);
            if let Some(space) = row.get("space") {
                if !in_space
                    && rest
                        .next_if(|(_, row)| row.get("space").is_some())
                        .is_some()
                {
                    self.count += 1;
                }
                in_space = true;
                let length = mul(rational(space)?, scale)?;
                self.out
                    .push(json!({"at": here, "onset": cursor.to_string(),
                    "duration": length.to_string()}));
                cursor = add(cursor, length)?;
                continue;
            }
            in_space = false;
            let (k, same) = rest.next().ok_or("canonical list is shorter")?;
            let there = child(canonical_at, k);
            if let Some(ratio) = text(row, "tuplet") {
                self.count += 1;
                let place = self.out.len();
                let (actual, normal) = ratio.split_once(':').ok_or("ratio")?;
                let factor = Rational::new(
                    normal.parse().map_err(|_| "ratio")?,
                    actual.parse().map_err(|_| "ratio")?,
                )?;
                let end = self.list(
                    rows(row, "/items"),
                    &child(&here, "items"),
                    rows(same, "/items"),
                    &child(&there, "items"),
                    cursor,
                    mul(scale, factor)?,
                )?;
                self.out.insert(
                    place,
                    json!({"at": here, "onset": cursor.to_string(),
                    "duration": sub(end, cursor)?.to_string()}),
                );
                cursor = end;
                continue;
            }
            let duration = rational(self.durations.get(&there).ok_or("no duration")?)?;
            let onset = rational(self.onsets.get(&there).ok_or("no onset")?)?;
            if onset != cursor {
                return Err(format!(
                    "{here}: onset {onset} is not at the cursor {cursor}"
                ));
            }
            self.out.push(json!({"at": here, "onset": onset.to_string(),
                "duration": duration.to_string()}));
            let end = add(onset, duration)?;
            let host = self.items.len();
            let heads = Self::heads(row, &here, same, &there);
            let silent = heads.iter().all(|head| head.cue);
            self.push(row, &here, &there, onset, end, 0, None, silent, heads);
            for (field, time) in [("graces", onset), ("tail_graces", end)] {
                let list = rows(row, &format!("/{field}"));
                for (j, grace) in list.iter().enumerate() {
                    let here = child(&child(&here, field), j);
                    let there = child(&child(&there, field), j);
                    let heads = Self::heads(grace, &here, &same[field][j], &there);
                    self.out
                        .push(json!({"at": here, "host": self.items[host].at}));
                    let order = if field == "graces" {
                        j as i64 - list.len() as i64
                    } else {
                        i64::MIN / 4 + j as i64
                    };
                    self.push(
                        grace,
                        &here,
                        &there,
                        time,
                        time,
                        order,
                        Some(host),
                        silent,
                        heads,
                    );
                }
            }
            cursor = end;
        }
        Ok(cursor)
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        row: &Value,
        at: &str,
        canonical: &str,
        onset: Rational,
        end: Rational,
        order: i64,
        host: Option<usize>,
        silent: bool,
        heads: Vec<Head>,
    ) {
        self.items.push(Item {
            measure: self.measure,
            voice: self.voice.clone(),
            index: self.count,
            at: at.into(),
            canonical: canonical.into(),
            onset,
            end,
            order,
            host,
            silent,
            kind: text(row, "type").unwrap_or_default().into(),
            dots: row["dots"].as_u64().unwrap_or(0) as u8,
            heads,
        });
        self.count += 1;
    }
}

struct Observed {
    input: Value,
    score: Score,
    named: HashMap<String, Value>,
    items: Vec<Item>,
}

fn values(score: &Score, rule: DerivationRule) -> HashMap<String, Value> {
    score
        .derive(rule)
        .into_iter()
        .map(|row| (row.address.pointer, row.value))
        .collect()
}

/// The answer for a refused file. The suite asks only for the places.
pub fn refused(refusal: &mujson_core::Refusal) -> Value {
    let capacity = refusal
        .diagnostics
        .iter()
        .any(|row| row.category().is_some());
    json!({
        "verdict": if capacity { "capacity" } else { "refuse" },
        "reasons": refusal.diagnostics.iter()
            .map(|row| json!({"at": row.pointer, "code": row.code, "message": row.message}))
            .collect::<Vec<_>>(),
    })
}

pub fn observe(bytes: &[u8]) -> Result<Value> {
    let (seen, mut out) = match mujson_core::read(bytes) {
        Ok(read) => Observed::new(bytes, read.score)?,
        Err(refusal) => return Ok(refused(&refusal)),
    };
    seen.repeats(&mut out)?;
    seen.passes(&mut out)?;
    seen.lyrics(&mut out)?;
    seen.ossias(&mut out)?;
    let view = seen.score.readings().next().ok_or("no reading")?;
    let by_measure = seen.by_measure();
    out.extend(seen.visits(&view, &by_measure));
    let sung = Singing::new(&seen, &view, &by_measure)?.printed()?;
    out.insert("sung".into(), json!(sung));
    Ok(Value::Object(out))
}

/// The number of heads in all visits of each checked reading, the printed one first.
#[allow(dead_code)] // for other programs that include this file
pub fn heads_by_reading(bytes: &[u8]) -> Result<Vec<usize>> {
    fn heads(value: &Value) -> usize {
        match value {
            Value::Object(row) => {
                usize::from(row.contains_key("note")) + row.values().map(heads).sum::<usize>()
            }
            Value::Array(rows) => rows.iter().map(heads).sum(),
            _ => 0,
        }
    }
    let score = mujson_core::read(bytes).map_err(|e| e.to_string())?.score;
    let input: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let measures = rows(&input, "/music/measures").iter();
    let heads: Vec<_> = measures.map(|row| heads(&row["voices"])).collect();
    let readings = score.readings();
    let visited = readings.map(|view| view.route.visits().iter().map(|row| heads[row.measure]));
    Ok(visited.map(Iterator::sum).collect())
}

/// Gives `see` what each checked reading of a score holds, the printed one first: the choices
/// that make it, its visits with all their passes, the sounding heads, the connected ties, the
/// ends of the sounds that they prolong, and what is sung in each language.
#[allow(dead_code)] // for other programs that include this file
pub fn readings(bytes: &[u8], mut see: impl FnMut(Result<Value>)) -> Result<()> {
    let read = mujson_core::read(bytes).map_err(|e| e.to_string())?;
    let (seen, _) = Observed::new(bytes, read.score)?;
    let by_measure = seen.by_measure();
    for view in seen.score.readings() {
        see(seen.reading(&view, &by_measure).map(Value::Object));
    }
    Ok(())
}

impl Observed {
    /// Reads the measures, items and heads, and answers what they are.
    fn new(bytes: &[u8], score: Score) -> Result<(Self, Map<String, Value>)> {
        let input: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let mut tagged = input.clone();
        let named: HashMap<_, _> = tag(&mut tagged).into_iter().collect();
        let score = if named.keys().any(|name| name.starts_with(TAG)) {
            let bytes = serde_json::to_vec(&tagged).map_err(|e| e.to_string())?;
            mujson_core::read(&bytes)
                .map_err(|e| format!("naming the rows changed the verdict: {e}"))?
                .score
        } else {
            score
        };
        let mut seen = Observed {
            input,
            score,
            named,
            items: vec![],
        };
        let mut out = Map::new();
        out.insert("verdict".into(), json!("accept"));
        seen.measures(&mut out)?;
        seen.items(&mut out)?;
        seen.heads(&mut out)?;
        Ok((seen, out))
    }

    fn input_row(&self, address: &mujson_core::DerivationAddress) -> Result<&Value> {
        let name = address.name.as_deref().ok_or("unnamed row")?;
        self.named
            .get(name)
            .ok_or_else(|| format!("unknown row {name}"))
    }

    fn measures(&self, out: &mut Map<String, Value>) -> Result<()> {
        let length = values(&self.score, DerivationRule::MeasureDuration);
        let count = values(&self.score, DerivationRule::MeasureCount);
        let number = values(&self.score, DerivationRule::MeasureNumber);
        let mut meters = BTreeMap::<_, Vec<_>>::new();
        for row in self.score.derive(DerivationRule::MeterInForce) {
            let Some(mujson_core::DerivationSubpart::Signature { staff, .. }) = row.address.subpart
            else {
                return Err("a time signature without a staff".into());
            };
            let rows = meters.entry(row.address.pointer).or_default();
            rows.push((staff, row.value));
        }
        let mut meter = None;
        let mut list = Vec::new();
        for (i, row) in rows(&self.input, "/music/measures").iter().enumerate() {
            let at = format!("/music/measures/{i}");
            meter = text(row, "time").or(meter);
            let mut bar = json!({
                "length": rational(row.get("length").unwrap_or_else(|| &length[&at]))?.to_string(),
                "meter": meter,
                "counted": row.get("numbered").unwrap_or(&count[&at]),
                "number": number[&at],
            });
            let common = mujson_core::Meter::parse(meter.unwrap_or_default())
                .map_err(str::to_owned)?
                .to_string();
            let own = meters.remove(&at).unwrap_or_default().into_iter();
            let own: Map<_, _> = own.filter(|(_, meter)| *meter != common).collect();
            if !own.is_empty() {
                bar["staff_meters"] = own.into();
            }
            list.push(bar);
        }
        out.insert("measures".into(), json!(list));
        Ok(())
    }

    fn items(&mut self, out: &mut Map<String, Value>) -> Result<()> {
        let durations = values(&self.score, DerivationRule::Duration);
        let onsets = values(&self.score, DerivationRule::Position);
        let canonical = serde_json::to_value(self.score.document()).map_err(|e| e.to_string())?;
        let homes: HashMap<_, _> = rows(&self.input, "/music/parts")
            .iter()
            .flat_map(|part| rows(part, "/voices"))
            .filter_map(|voice| Some((text(voice, "id")?, text(voice, "staff")?)))
            .collect();
        let mut list = Vec::new();
        for (measure, row) in rows(&self.input, "/music/measures").iter().enumerate() {
            for (voice, written) in row
                .get("voices")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                let at = child(&format!("/music/measures/{measure}/voices"), voice);
                let mut walk = Walk {
                    durations: &durations,
                    onsets: &onsets,
                    measure,
                    voice: voice.clone(),
                    count: 0,
                    items: std::mem::take(&mut self.items),
                    out: std::mem::take(&mut list),
                };
                // The factor of the home staff (core.md, Section 7.1).
                let bar = &out["measures"][measure];
                let factor = match homes
                    .get(voice.as_str())
                    .map(|staff| &bar["staff_meters"][staff])
                {
                    Some(Value::String(own)) => {
                        nominal(&bar["meter"])?.checked_div(nominal(&json!(own))?)?
                    }
                    _ => Rational::ONE,
                };
                walk.list(
                    written.as_array().unwrap(),
                    &at,
                    rows(&canonical, &at),
                    &at,
                    Rational::ZERO,
                    factor,
                )?;
                (self.items, list) = (walk.items, walk.out);
            }
        }
        out.insert("items".into(), json!(list));
        Ok(())
    }

    fn heads(&mut self, out: &mut Map<String, Value>) -> Result<()> {
        let mut staff = values(&self.score, DerivationRule::NoteStaff);
        staff.extend(values(&self.score, DerivationRule::GraceStaff));
        let mut list = Vec::new();
        for item in &self.items {
            for head in &item.heads {
                let default = staff.get(&head.canonical).unwrap_or(&Value::Null);
                let mut row = json!({"at": head.at,
                    "staff": head.staff.as_ref().map_or(default.clone(), |s| json!(s))});
                if let Some(pitch) = Pitch::parse(&head.note) {
                    row["midi"] = json!(pitch.midi());
                } else if head.note != "rest" {
                    row["instrument"] = json!(head.note);
                }
                list.push(row);
            }
        }
        out.insert("heads".into(), json!(list));
        Ok(())
    }

    fn repeats(&self, out: &mut Map<String, Value>) -> Result<()> {
        let mut list = Vec::new();
        for repeat in self.score.routes().repeats() {
            let Some(row) = repeat.id.as_ref().and_then(|name| self.named.get(name)) else {
                continue;
            };
            let open = repeat.kind == RepeatKind::Open;
            list.push(
                json!({"at": row["at"], "first": repeat.first, "last": repeat.last,
                "rounds": (!open).then_some(repeat.rounds),
                "returns": (!open).then(|| repeat.return_measures().collect::<Vec<_>>())}),
            );
        }
        out.insert("repeats".into(), json!(list));
        let strophic = self.score.derive(DerivationRule::StrophicRepeat);
        let value = match strophic.first().map(|row| &row.value) {
            Some(value) if !value.is_null() => json!({
                "first": measure_of(&value[0][0])?, "last": measure_of(&value[0][1])?,
                "rounds": value[1]}),
            _ => Value::Null,
        };
        out.insert("strophic".into(), value);
        Ok(())
    }

    fn passes(&self, out: &mut Map<String, Value>) -> Result<()> {
        let items: HashMap<_, _> = self
            .items
            .iter()
            .map(|item| (item.canonical.as_str(), item.at.as_str()))
            .collect();
        let times = values(&self.score, DerivationRule::PassSetTimes);
        let mut list = Vec::new();
        for row in self.score.derive(DerivationRule::PassSetOf) {
            let at = match items.get(row.address.pointer.as_str()) {
                Some(at) => json!(at),
                None => self.input_row(&row.address)?["at"].clone(),
            };
            let of = match &row.value {
                Value::Null => Value::Null,
                pair => json!([measure_of(&pair[0])?, measure_of(&pair[1])?]),
            };
            list.push(json!({"at": at, "of": of, "times": times[&row.address.pointer]}));
        }
        out.insert("passes".into(), json!(list));
        Ok(())
    }

    fn syllables(&self) -> Vec<Syllable<'_>> {
        let mut heads = HashMap::new();
        for (i, item) in self.items.iter().enumerate() {
            for (j, head) in item.heads.iter().enumerate() {
                if let Some(name) = &head.name {
                    heads.insert(name.as_str(), (i, j));
                }
            }
        }
        let mut list = Vec::new();
        for (part, lines) in self
            .input
            .get("lyrics")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            for (l, line) in lines.as_array().unwrap().iter().enumerate() {
                let path = child(&child("/lyrics", part), l);
                for (w, word) in rows(line, "/words").iter().enumerate() {
                    for (s, row) in word.as_array().unwrap().iter().enumerate() {
                        list.push(Syllable {
                            at: format!("{path}/words/{w}/{s}"),
                            part,
                            line,
                            line_index: l,
                            head: heads[text(row, "note_id").unwrap()],
                            extender: row["extender"] == true,
                        });
                    }
                }
            }
        }
        list
    }

    /// The repeat, or else the measure, in which the lines are counted at a syllable.
    fn place(&self, row: &Syllable<'_>) -> (Option<usize>, usize) {
        let measure = self.items[row.head.0].measure;
        match self.score.routes().containing_repeats(measure).last() {
            Some(&repeat) => (Some(repeat), 0),
            None => (None, measure),
        }
    }

    /// The passes and the written extender end of each syllable.
    fn lyric_values(&self) -> Result<(LyricPasses, ExtenderEnds)> {
        let syllables = self.syllables();
        let sings = |row: &&Syllable<'_>| !self.items[row.head.0].silent;
        // The lines of each language group with a syllable in the place (core, Section 13.3).
        let mut lines: BTreeMap<_, BTreeSet<usize>> = BTreeMap::new();
        for row in syllables.iter().filter(sings) {
            let here = (row.group(), self.place(row));
            lines.entry(here).or_default().insert(row.line_index);
        }
        let list = |value: &Value| -> BTreeSet<u64> {
            let list = value.as_array().into_iter().flatten();
            list.filter_map(Value::as_u64).collect()
        };
        let default = values(&self.score, DerivationRule::LyricRound);
        let mut passes = HashMap::new();
        for row in &syllables {
            // Words under silent cue notes have no passes, whatever their line writes.
            let value = if !sings(&row) {
                Some(BTreeSet::new())
            } else if let Some(times) = row.line.get("times") {
                Some(list(times))
            } else if lines[&(row.group(), self.place(row))].len() == 1 {
                None
            } else {
                Some(list(&default[&row.at]))
            };
            passes.insert(row.at.clone(), value);
        }
        let mut ends = HashMap::new();
        for row in self.score.derive(DerivationRule::LyricExtenderEnd) {
            let at = &row.value[1];
            let offset = &at["offset"];
            let offset = if offset.is_string() {
                rational(offset)?
            } else {
                Rational::new(
                    offset["numerator"].as_i64().ok_or("offset")?,
                    offset["denominator"].as_u64().ok_or("offset")? as u32,
                )?
            };
            ends.insert(
                row.address.pointer,
                (measure_of(&at["measure_id"])?, offset),
            );
        }
        Ok((passes, ends))
    }

    fn lyrics(&self, out: &mut Map<String, Value>) -> Result<()> {
        let (passes, ends) = self.lyric_values()?;
        let default = values(&self.score, DerivationRule::LyricRound);
        let list: Vec<_> = self
            .syllables()
            .iter()
            .map(|row| {
                let end = ends.get(&row.at).filter(|_| row.extender);
                let passes = passes[&row.at].as_ref().map(|passes| json!(passes));
                json!({"at": row.at, "passes": passes.as_ref().unwrap_or(&default[&row.at]),
                "extender_end": end.map(|(measure, offset)| json!([measure, offset.to_string()]))})
            })
            .collect();
        out.insert("lyrics".into(), json!(list));
        Ok(())
    }

    fn ossias(&self, out: &mut Map<String, Value>) -> Result<()> {
        let mut list = Vec::new();
        for ossia in self.score.routes().ossias().groups() {
            let row = ossia
                .id
                .as_ref()
                .and_then(|name| self.named.get(name))
                .ok_or("ossia")?;
            let choice = ossia.kind == mujson_core::OssiaKind::Choice;
            list.push(json!({"at": row["at"],
                "from": [json!(ossia.from.measure), json!(ossia.from.offset.to_string())],
                "to": [json!(ossia.to.measure), json!(ossia.to.offset.to_string())],
                "main_voices": choice.then_some(&ossia.main_voices)}));
        }
        out.insert("ossias".into(), json!(list));
        Ok(())
    }

    fn by_measure(&self) -> Vec<Vec<usize>> {
        let mut by_measure = vec![Vec::new(); rows(&self.input, "/music/measures").len()];
        for (i, item) in self.items.iter().enumerate() {
            by_measure[item.measure].push(i);
        }
        by_measure
    }

    /// Everything of one reading that `readings` gives.
    #[allow(dead_code)] // for `readings`
    fn reading(
        &self,
        view: &ReadingView<'_>,
        by_measure: &[Vec<usize>],
    ) -> Result<Map<String, Value>> {
        let mut out = self.visits(view, by_measure);
        out.insert("switches".into(), json!(view.switches));
        out.insert("content".into(), json!(view.content));
        let passes = view.route.visits().iter().map(|visit| {
            let counted: Vec<_> = visit.repeats.iter().map(|pass| pass.counted).collect();
            json!([counted, visit.navigation_jump])
        });
        out.insert("passes".into(), passes.collect());

        let singing = Singing::new(self, view, by_measure)?;
        let held = singing.held()?;
        let at = |&(visit, item, head): &Sound| json!([visit, self.items[item].heads[head].at]);
        let ties = held.ties.iter().map(|(a, b)| json!([at(a), at(b)]));
        out.insert("ties".into(), ties.collect());
        let ends: BTreeMap<_, _> = held.ends.iter().collect();
        let ends = ends.iter().map(|(a, end)| json!([at(a), end.to_string()]));
        out.insert("held".into(), ends.collect());
        let syllables = self.syllables();
        let groups: BTreeSet<_> = syllables.iter().map(Syllable::group).collect();
        let sung = groups.into_iter().map(|group| {
            let sung = singing.sung(&held, |row| row.group() == group)?;
            Ok(json!([group, sung]))
        });
        out.insert("sung".into(), sung.collect::<Result<_>>()?);
        Ok(out)
    }

    /// The visits of a reading and the heads that sound on each.
    fn visits(&self, view: &ReadingView<'_>, by_measure: &[Vec<usize>]) -> Map<String, Value> {
        let model = self.score.routes();
        let mut out = Map::new();
        let (mut visits, mut sounding) = (Vec::new(), Vec::new());
        for (i, visit) in view.route.visits().iter().enumerate() {
            let passes: Vec<_> = visit
                .repeats
                .iter()
                .map(|pass| {
                    let repeat = &model.repeats()[pass.repeat];
                    json!([repeat.first, repeat.last, pass.printed])
                })
                .collect();
            visits.push(
                json!({"measure": visit.measure, "from": visit.from.to_string(),
                "to": visit.to.to_string(), "ordinal": visit.ordinal,
                "round": visit.navigation_round, "passes": passes}),
            );
            let mut heads: Vec<&str> = Vec::new();
            for &k in &by_measure[visit.measure] {
                for j in 0..self.items[k].heads.len() {
                    if self.sounds(view, i + 1, k, j) {
                        heads.push(&self.items[k].heads[j].at);
                    }
                }
            }
            heads.sort_unstable();
            sounding.push(json!(heads));
        }
        out.insert("visits".into(), json!(visits));
        out.insert("sounding".into(), json!(sounding));
        out
    }

    /// Whether a head is selected on an occurrence (one-based) and is not silent.
    fn sounds(&self, view: &ReadingView<'_>, occurrence: usize, item: usize, head: usize) -> bool {
        let item = &self.items[item];
        let silent = item.silent || item.host.is_none() && item.heads[head].cue;
        !item.rest() && !silent && view.selects_head(occurrence, &item.voice, item.index, head)
    }
}

struct Syllable<'a> {
    at: String,
    part: &'a str,
    line: &'a Value,
    line_index: usize,
    head: (usize, usize),
    extender: bool,
}

impl Syllable<'_> {
    /// The language group: the part, and the language in lower case.
    fn group(&self) -> (&str, Option<String>) {
        let language = text(self.line, "language");
        (self.part, language.map(str::to_ascii_lowercase))
    }
}

/// A sounding of a head: the visit, the item and the head.
type Sound = (usize, usize, usize);

/// What ties connect in a reading.
#[derive(Default)]
struct Held {
    /// The two ends of each connected tie.
    ties: Vec<(Sound, Sound)>,
    /// For each sound that a tie prolongs, the end of the last note tied to it.
    ends: HashMap<Sound, Rational>,
}

/// An attack: its time on the reading and its order at that moment.
type Attack = (Rational, i64);

/// One sounding of a head (core, Section 10.2).
#[derive(Clone)]
struct Instance {
    visit: usize,
    item: usize,
    head: usize,
    first: Attack,
    last: Attack,
    end: Rational,
}

impl Instance {
    fn sound(&self) -> Sound {
        (self.visit, self.item, self.head)
    }
}

/// What is sung in a reading, written from core.md, Sections 10.2 and 13.4.
struct Singing<'a> {
    seen: &'a Observed,
    view: &'a ReadingView<'a>,
    by_measure: &'a [Vec<usize>],
    /// The time at which each visit starts.
    starts: Vec<Rational>,
    parts: HashMap<String, usize>,
}

impl<'a> Singing<'a> {
    fn new(
        seen: &'a Observed,
        view: &'a ReadingView<'a>,
        by_measure: &'a [Vec<usize>],
    ) -> Result<Self> {
        let mut starts = vec![Rational::ZERO];
        for visit in view.route.visits() {
            starts.push(add(*starts.last().unwrap(), sub(visit.to, visit.from)?)?);
        }
        let mut parts = HashMap::new();
        for (i, part) in rows(&seen.input, "/music/parts").iter().enumerate() {
            for voice in rows(part, "/voices") {
                if let Some(name) = text(voice, "id") {
                    parts.insert(name.to_owned(), i);
                }
            }
        }
        Ok(Self {
            seen,
            view,
            by_measure,
            starts,
            parts,
        })
    }

    /// The time of an offset on a visit (from 0), cut at the end of the visit.
    /// The pitch as which a head is compared (core, Section 7.2).
    fn level(&self, note: &str) -> Option<Pitch> {
        let mut instruments = rows(&self.seen.input, "/music/parts")
            .iter()
            .flat_map(|part| rows(part, "/instruments"));
        let instrument = instruments.find(|row| row["id"] == note);
        let position = instrument.and_then(|row| row["position"].as_i64());
        Pitch::parse(note).or(position.map(|n| Pitch::at_position(n as i8)))
    }

    fn at(&self, visit: usize, offset: Rational) -> Result<Rational> {
        let row = &self.view.route.visits()[visit];
        add(self.starts[visit], sub(offset.min(row.to), row.from)?)
    }

    /// The number of route transitions before a visit: equal numbers are one stretch.
    fn stretch(&self, visit: usize) -> usize {
        self.view
            .route
            .transitions()
            .iter()
            .filter(|t| t.after_visit <= visit)
            .count()
    }

    /// What is sung in a program that chooses no language: the first group of each part. Words
    /// under silent cue notes are read as if they were absent.
    fn printed(&self) -> Result<Vec<Value>> {
        let syllables = self.seen.syllables();
        if syllables.is_empty() {
            return self.sung(&Held::default(), |_| false);
        }
        let mut groups = HashMap::new();
        for row in &syllables {
            if !self.seen.items[row.head.0].silent {
                groups.entry(row.part).or_insert_with(|| row.group());
            }
        }
        self.sung(&self.held()?, |row| {
            groups.get(row.part) == Some(&row.group())
        })
    }

    /// What is sung on each visit of the chosen syllables, one language group in each part.
    fn sung(&self, held: &Held, choose: impl Fn(&Syllable<'_>) -> bool) -> Result<Vec<Value>> {
        let visits = self.view.route.visits();
        let mut out = vec![Vec::new(); visits.len()];
        let syllables = self.seen.syllables();
        let (passes, ends) = self.seen.lyric_values()?;
        let model = self.seen.score.routes();
        let measures: HashMap<_, _> = rows(&self.seen.input, "/music/measures")
            .iter()
            .enumerate()
            .filter_map(|(i, row)| Some((text(row, "id")?, i)))
            .collect();
        // (part, line or voice) -> attacks, and the sung syllables.
        let mut attacks: BTreeMap<(&str, Singer), BTreeSet<Rational>> = BTreeMap::new();
        let mut sung = Vec::new();
        for row in syllables.iter().filter(|row| choose(row)) {
            let item = &self.seen.items[row.head.0];
            let range = row
                .line
                .get("of")
                .and_then(Value::as_array)
                .map(|pair| [0, 1].map(|i| measures[pair[i].as_str().unwrap()]));
            for (v, visit) in visits.iter().enumerate() {
                if visit.measure != item.measure {
                    continue;
                }
                let pass = match range {
                    Some([a, b]) => visit
                        .repeats
                        .iter()
                        .find(|pass| {
                            let repeat = &model.repeats()[pass.repeat];
                            (repeat.first, repeat.last) == (a, b)
                        })
                        .map(|pass| pass.printed),
                    None => Some(
                        visit
                            .repeats
                            .last()
                            .map_or(visit.ordinal, |pass| pass.printed),
                    ),
                };
                let passes = &passes[&row.at];
                let sings = |pass| passes.as_ref().is_none_or(|list| list.contains(&pass));
                if !pass.is_some_and(|pass| sings(u64::from(pass))) {
                    continue;
                }
                // The lowest sounding head of the item.
                let lowest = (0..item.heads.len())
                    .filter(|&j| self.seen.sounds(self.view, v + 1, row.head.0, j))
                    .min_by_key(|&j| (self.level(&item.heads[j].note), j));
                let Some(head) = lowest else { continue };
                let from = self.at(v, item.onset)?;
                attacks
                    .entry((row.part, Singer::Line(row.line_index)))
                    .or_default()
                    .insert(from);
                attacks
                    .entry((row.part, Singer::Voice(&item.voice)))
                    .or_default()
                    .insert(from);
                sung.push((row, v, from, head));
            }
        }
        for (row, v, from, head) in sung {
            let item = &self.seen.items[row.head.0];
            let mut to = held
                .ends
                .get(&(v, row.head.0, head))
                .copied()
                .unwrap_or(self.at(v, item.end)?);
            if let Some(&end) = ends.get(&row.at).filter(|_| row.extender) {
                to = to.max(self.extended(v, item, end)?);
            }
            for singer in [Singer::Line(row.line_index), Singer::Voice(&item.voice)] {
                let next = attacks[&(row.part, singer)]
                    .iter()
                    .find(|&&next| next > from);
                to = next.map_or(to, |&next| to.min(next));
            }
            out[v].push(json!({"at": row.at, "from": from.to_string(), "to": to.to_string()}));
        }
        Ok(out.into_iter().map(Value::Array).collect())
    }

    /// The end of an extender in the reading: its written end, the first route transition or
    /// the first item that is not selected.
    fn extended(&self, visit: usize, item: &Item, end: (usize, Rational)) -> Result<Rational> {
        let visits = self.view.route.visits();
        let stretch = self.stretch(visit);
        let mut until = self.at(visit, item.end)?;
        for (v, row) in visits.iter().enumerate().skip(visit) {
            if self.stretch(v) != stretch {
                break;
            }
            for &k in &self.by_measure[row.measure] {
                let next = &self.seen.items[k];
                let later = v > visit || next.onset > item.onset;
                if next.voice != item.voice
                    || next.host.is_some()
                    || !later
                    || next.onset < row.from
                {
                    continue;
                }
                if (row.measure, next.onset) >= end && row.measure == end.0
                    || !(0..next.heads.len()).any(|j| self.seen.sounds(self.view, v + 1, k, j))
                {
                    return Ok(until);
                }
                until = self.at(v, next.end)?;
            }
            if row.measure == end.0 && row.from < end.1 && end.1 <= row.to {
                break;
            }
        }
        Ok(until)
    }

    /// The strokes of the measured tremolos (core, Section 10.5): for each member item, its
    /// place in the pair, the number of members, N, and the length of a stroke.
    fn tremolos(&self) -> Result<HashMap<usize, (i64, i64, i64, Rational)>> {
        let mut names = HashMap::new();
        for (i, item) in self.seen.items.iter().enumerate() {
            for name in item.heads.iter().filter_map(|head| head.name.as_deref()) {
                names.insert(name, i);
            }
        }
        let mut out = HashMap::new();
        for row in rows(&self.seen.input, "/music/spans/tremolo") {
            let from = names[text(row, "from").unwrap()];
            let to = text(row, "to").map(|name| names[name]);
            let item = &self.seen.items[from];
            let value = written_value_duration(&item.kind, item.dots).ok_or("tremolo value")?;
            let power = row["slashes"].as_u64().unwrap() as u32
                + written_value_beam_levels(&item.kind).ok_or("tremolo value")?;
            let count = mul(value, Rational::new(1 << power, 1)?)?
                .whole()
                .ok_or("strokes")?;
            let mut total = sub(item.end, item.onset)?;
            if let Some(to) = to {
                total = add(
                    total,
                    sub(self.seen.items[to].end, self.seen.items[to].onset)?,
                )?;
            }
            let step = total.checked_div(Rational::new(count, 1)?)?;
            let members = 1 + i64::from(to.is_some());
            out.insert(from, (0, members, count, step));
            if let Some(to) = to {
                out.insert(to, (1, members, count, step));
            }
        }
        Ok(out)
    }

    /// The connected ties, and the sounds that they prolong.
    fn held(&self) -> Result<Held> {
        let ties = rows(&self.seen.input, "/music/spans/tie");
        let mut held = Held::default();
        if ties.is_empty() {
            return Ok(held);
        }
        let seen = self.seen;
        let tremolos = self.tremolos()?;
        let mut instances: Vec<Instance> = Vec::new();
        let mut strokes: HashMap<(usize, Key<'_>), Vec<(Attack, usize)>> = HashMap::new();
        let mut rests: HashMap<&str, Vec<Attack>> = HashMap::new();
        let mut spans: HashMap<&str, Vec<(Rational, Rational)>> = HashMap::new();
        for (v, visit) in self.view.route.visits().iter().enumerate() {
            for &k in &self.by_measure[visit.measure] {
                let item = &seen.items[k];
                if item.rest() {
                    if self.view.selects_head(v + 1, &item.voice, item.index, 0) {
                        rests
                            .entry(&item.voice)
                            .or_default()
                            .push((self.at(v, item.onset)?, 0));
                    }
                    continue;
                }
                for (j, head) in item.heads.iter().enumerate() {
                    let Some(key) = head.key() else {
                        continue;
                    };
                    if !seen.sounds(self.view, v + 1, k, j) {
                        continue;
                    }
                    let start = self.at(v, item.onset)?;
                    let mut row = Instance {
                        visit: v,
                        item: k,
                        head: j,
                        first: (start, item.order),
                        last: (start, item.order),
                        end: self.at(v, item.end)?,
                    };
                    let key = (self.parts[&item.voice], key);
                    let attacks = strokes.entry(key).or_default();
                    if let Some(&(place, members, count, step)) = tremolos.get(&k) {
                        let base = if place == 0 {
                            start
                        } else {
                            sub(start, sub(item.end, item.onset)?)?
                        };
                        let mut n = place;
                        while n < count {
                            let at = add(base, mul(step, Rational::new(n, 1)?)?)?;
                            attacks.push(((at, 0), instances.len()));
                            if n == place {
                                row.first = (at, 0);
                            }
                            row.last = (at, 0);
                            row.end = add(at, step)?;
                            spans.entry(&item.voice).or_default().push((at, row.end));
                            n += members;
                        }
                    } else {
                        attacks.push((row.first, instances.len()));
                        spans
                            .entry(&item.voice)
                            .or_default()
                            .push((row.first.0, row.end));
                    }
                    instances.push(row);
                }
            }
        }
        strokes.values_mut().for_each(|list| list.sort_unstable());
        rests.values_mut().for_each(|list| list.sort_unstable());
        for list in spans.values_mut() {
            list.sort_unstable();
            let mut merged: Vec<(Rational, Rational)> = Vec::new();
            for &(a, b) in list.iter() {
                match merged.last_mut() {
                    Some(last) if a <= last.1 => last.1 = last.1.max(b),
                    _ => merged.push((a, b)),
                }
            }
            *list = merged;
        }
        let mut names = HashMap::new();
        for (i, row) in instances.iter().enumerate() {
            if let Some(name) = &seen.items[row.item].heads[row.head].name {
                names.entry(name.as_str()).or_insert_with(Vec::new).push(i);
            }
        }
        // The second ends in order of attack; each connects to the latest first end that holds.
        let mut seconds = Vec::new();
        for (t, tie) in ties.iter().enumerate() {
            for &b in names.get(text(tie, "to").unwrap()).into_iter().flatten() {
                seconds.push((instances[b].first, t, b));
            }
        }
        seconds.sort_unstable();
        let mut continued: BTreeSet<(Attack, usize)> = BTreeSet::new();
        let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
        for (_, t, b) in seconds {
            let second = &instances[b];
            let from = text(&ties[t], "from").unwrap();
            let key = |row: &Instance| {
                let item = &seen.items[row.item];
                (self.parts[&item.voice], item.heads[row.head].key().unwrap())
            };
            let mut firsts = names.get(from).cloned().unwrap_or_default();
            firsts.sort_by_key(|&a| instances[a].first);
            let found = firsts.into_iter().rev().find(|&a| {
                let first = &instances[a];
                if first.last >= second.first {
                    return false;
                }
                if first.end > second.first.0 {
                    return true;
                }
                let voice = seen.items[first.item].voice.as_str();
                // From the end of `a`; a grace ends directly after its own attack.
                let after = if first.end == first.last.0 {
                    first.last
                } else {
                    (first.end, i64::MIN)
                };
                let between = |at: Attack| after <= at && at < second.first;
                let struck = strokes[&key(second)].iter().any(|&(at, i)| {
                    between(at) && !(i == a && at == first.last) && !continued.contains(&(at, i))
                });
                if struck
                    || rests
                        .get(voice)
                        .is_some_and(|list| list.iter().any(|&at| between(at)))
                {
                    return false;
                }
                first.end == second.first.0
                    || self.stretch(first.visit) == self.stretch(second.visit)
                        && spans[voice]
                            .iter()
                            .any(|&(x, y)| x <= first.end && second.first.0 <= y)
            });
            if let Some(a) = found {
                continued.insert((second.first, b));
                held.ties.push((instances[a].sound(), second.sound()));
                next.entry(a).or_default().push(b);
            }
        }
        for (a, row) in instances.iter().enumerate() {
            let (mut todo, mut done, mut end) = (vec![a], BTreeSet::new(), None::<Rational>);
            while let Some(i) = todo.pop() {
                if done.insert(i) {
                    let until = instances[i].end;
                    end = Some(end.map_or(until, |end| end.max(until)));
                    todo.extend(next.get(&i).into_iter().flatten());
                }
            }
            if done.len() > 1 {
                held.ends.insert(row.sound(), end.unwrap());
            }
        }
        Ok(held)
    }
}

/// What makes two syllables belong to one singer: the line, or the voice.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Singer<'a> {
    Line(usize),
    Voice(&'a str),
}
