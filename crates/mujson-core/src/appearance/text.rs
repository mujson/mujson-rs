use super::*;
use crate::printed_text::PrintedText;
use crate::schema::{
    BassFigureStyle, DirectionStyle, LyricStyle, Mark, MarkDetail, OtherArticulationStyle,
};
use crate::Document;

pub(crate) fn normalize(document: &mut Document, ctx: &mut Context<'_>) {
    let mut appearance = document.appearance.take().unwrap_or_default();
    for (m, bar) in document.music.measures.iter_mut().enumerate() {
        ctx.measure.clone_from(&bar.id);
        let Some(directions) = &mut bar.directions else {
            continue;
        };
        macro_rules! text_rows {
            ($field:ident, $row:ident, $text:expr $(, $automatic:expr)?) => {
                for (i, $row) in directions.$field.iter_mut().flatten().enumerate() {
                    let Some(owner) = $row.id.as_deref() else { continue };
                    if let Some(text) = $text {
                        let at = format!("/music/measures/{m}/directions/{}/{i}/text", stringify!($field));
                        strip(text, &at, ctx, |shape, ctx| {
                            set(&mut appearance.direction, "direction", |row| row.of == owner,
                                DirectionStyle { of: owner.into(), ..Default::default() }, |row| &mut row.bracketed, shape, ctx)
                        });
                    }
                    $($automatic;)?
                }
            };
        }
        text_rows!(rehearsal, row, Some(&mut row.text));
        text_rows!(harmony, row, row.text.as_mut(), omit_auto(&mut row.text));
        for (i, row) in directions.harmony.iter_mut().flatten().enumerate() {
            let at = format!("/music/measures/{m}/directions/harmony/{i}/text");
            let part = ctx
                .index
                .name(&row.staff)
                .and_then(|staff| document.music.parts.get(staff.part?)?.id.as_deref());
            harmony_style_text(row, part, &mut appearance, &at, ctx);
        }
        for (i, row) in directions.figured_bass.iter_mut().flatten().enumerate() {
            let Some(owner) = row.id.as_deref() else {
                continue;
            };
            for (j, figure) in row.figures.iter_mut().enumerate() {
                let shape = match (figure.prefix.as_deref(), figure.suffix.as_deref()) {
                    (Some("("), Some(")")) => "round",
                    (Some("["), Some("]")) => "square",
                    _ => continue,
                };
                if figure.number.is_none() && figure.extend.is_none() {
                    continue;
                }
                let index = j as u32 + 1;
                if set(
                    &mut appearance.bass_figure,
                    "bass_figure",
                    |row| row.of == owner && row.figure == index,
                    BassFigureStyle {
                        of: owner.into(),
                        figure: index,
                        ..Default::default()
                    },
                    |row| &mut row.bracketed,
                    shape,
                    ctx,
                ) {
                    figure.prefix = None;
                    figure.suffix = None;
                    ctx.notice(
                        "equivalent_spelling",
                        format!("/music/measures/{m}/directions/figured_bass/{i}/figures/{j}"),
                        format_args!("{BRACKETS}"),
                    );
                }
            }
        }
        text_rows!(dynamic, row, row.text.as_mut(), omit_auto(&mut row.text));
        text_rows!(text, row, Some(&mut row.text));
        text_rows!(tempo, row, row.text.as_mut(), omit_auto(&mut row.text));
    }

    // Mark text belongs either to a head or to the representative of its chord.
    let mut inscriptions = Vec::new();
    for bar in ctx.index.measures() {
        for item in bar.voices.iter().flat_map(|voice| &voice.items) {
            if item.heads.is_empty() {
                continue;
            }
            let record = document
                .rhythm_at(&item.pointer)
                .expect("indexed rhythmic record");
            for head in &item.heads {
                let authored = record
                    .head(head.position.head.unwrap())
                    .expect("indexed head");
                let Some(owner) = authored.id else { continue };
                let representative = item.representative;
                let mut collect = |pointer: &str, marks: &[Mark]| {
                    if marks
                        .iter()
                        .any(|mark| mark.articulation_entries().is_some())
                    {
                        inscriptions.push((pointer.to_owned(), owner.to_owned(), bar.name.clone()));
                    }
                };
                collect(&head.pointer, authored.marks);
                if item.kind == crate::ItemKind::Chord && head.position.head == representative {
                    collect(&item.pointer, record.marks());
                }
            }
        }
    }
    for (pointer, owner, measure) in inscriptions {
        let Some(marks) = document.marks_at_mut(&pointer) else {
            continue;
        };
        for (i, mark) in marks.iter_mut().enumerate() {
            let Mark::Detail(mark) = mark else { continue };
            let MarkDetail::OtherArticulation(row) = mark.as_mut() else {
                continue;
            };
            for (j, text) in row.texts.iter_mut().enumerate() {
                if !text.0.contains(['(', '[']) {
                    continue;
                }
                ctx.event = Some(owner.clone());
                ctx.measure.clone_from(&measure);
                let at = format!("{pointer}/marks/{i}/other_articulation/texts/{j}");
                let entry = j as u32 + 1;
                strip(&mut text.0, &at, ctx, |shape, ctx| {
                    set(
                        &mut appearance.other_articulation,
                        "other_articulation",
                        |row| row.of == owner && row.entry == entry,
                        OtherArticulationStyle {
                            of: owner.clone(),
                            entry,
                            ..Default::default()
                        },
                        |row| &mut row.bracketed,
                        shape,
                        ctx,
                    )
                });
            }
        }
    }
    for (part, lines) in document.lyrics.iter_mut().flat_map(|rows| &mut rows.0) {
        for (i, line) in lines.iter_mut().enumerate() {
            for (j, word) in line.words.iter_mut().enumerate() {
                for (k, syllable) in word.0.iter_mut().enumerate() {
                    let owner = &syllable.note_id;
                    ctx.event = Some(owner.clone());
                    ctx.measure = ctx
                        .index
                        .written_position(owner)
                        .and_then(|at| ctx.index.measures()[at.measure].name.clone());
                    let at = format!("{}/{i}/words/{j}/{k}/text", child("/lyrics", &*part));
                    let line = i as u32 + 1;
                    strip(&mut syllable.text, &at, ctx, |shape, ctx| {
                        set(
                            &mut appearance.lyric,
                            "lyric",
                            |row| row.of == *owner && row.line == line,
                            LyricStyle {
                                of: owner.clone(),
                                line,
                                ..Default::default()
                            },
                            |row| &mut row.bracketed,
                            shape,
                            ctx,
                        )
                    });
                }
            }
        }
    }
    ctx.event = None;
    ctx.measure = None;
    if !ctx.appearance_order.is_empty() {
        document.appearance = Some(appearance);
    }
}

/// A chord-symbol text that a style prints is written as that style
/// (canonical, Section 2.8): equal to the effective style, the text is omitted; equal to
/// another style, the differing fields go to the chord's own style row, which
/// needs the chord's name and must not already choose those fields.
fn harmony_style_text(
    row: &mut crate::schema::Harmony,
    part: Option<&str>,
    appearance: &mut crate::schema::Appearance,
    at: &str,
    ctx: &mut Context<'_>,
) {
    use crate::harmony::{ChordSymbol, STYLE_FIELDS};
    let Some(text) = row.text.as_deref() else {
        return;
    };
    let Ok(printed) = PrintedText::parse(text) else {
        return;
    };
    let mut characters = String::new();
    for run in printed.runs() {
        match run {
            crate::printed_text::PrintRun::Text {
                text,
                emphasis: crate::printed_text::Emphasis::Plain,
            } => characters.push_str(text),
            _ => return,
        }
    }
    let Some(chord) = ChordSymbol::parse(&row.value) else {
        return;
    };
    let own = row.id.as_deref().and_then(|id| {
        appearance
            .harmony_style
            .iter()
            .flatten()
            .find(|style| style.of == id)
    });
    let own: [Option<&str>; 6] = own.map_or([None; 6], |row| {
        [
            row.major_seventh.as_deref(),
            row.minor.as_deref(),
            row.diminished.as_deref(),
            row.half_diminished.as_deref(),
            row.augmented.as_deref(),
            row.note_names.as_deref(),
        ]
    });
    let policy = |style: Option<&crate::schema::HarmonyPolicy>| -> [Option<String>; 6] {
        style.map_or_else(Default::default, |row| {
            [
                row.major_seventh.clone(),
                row.minor.clone(),
                row.diminished.clone(),
                row.half_diminished.clone(),
                row.augmented.clone(),
                row.note_names.clone(),
            ]
        })
    };
    let part_style = policy(part.and_then(|part| {
        appearance
            .part
            .iter()
            .flatten()
            .find(|row| row.of == part)?
            .harmony_style
            .as_ref()
    }));
    let global = appearance
        .global
        .as_ref()
        .and_then(|row| row.harmony_style.as_ref());
    let global: [Option<String>; 6] = global.map_or_else(Default::default, |row| {
        [
            row.major_seventh.clone(),
            row.minor.clone(),
            row.diminished.clone(),
            row.half_diminished.clone(),
            row.augmented.clone(),
            row.note_names.clone(),
        ]
    });
    let applies = |i: usize| chord.admits_style(STYLE_FIELDS[i].0);
    let effective: [bool; 6] = std::array::from_fn(|i| {
        let value = own[i].or(part_style[i].as_deref()).or(global[i].as_deref());
        applies(i) && value == Some(STYLE_FIELDS[i].2)
    });
    let Some(style) = (0..64u8)
        .map(|bits| std::array::from_fn::<bool, 6, _>(|i| bits & (1 << i) != 0 && applies(i)))
        .find(|style| chord.printed(*style) == characters)
    else {
        return;
    };
    let changes: Vec<usize> = (0..6).filter(|&i| style[i] != effective[i]).collect();
    if !changes.is_empty() {
        let Some(id) = row.id.as_deref() else {
            return;
        };
        if changes.iter().any(|&i| own[i].is_some()) {
            return;
        }
        let rows = appearance.harmony_style.get_or_insert_with(|| {
            ctx.appearance_order.push("harmony_style".into());
            Vec::new()
        });
        let style_row = if let Some(i) = rows.iter().position(|style| style.of == id) {
            &mut rows[i]
        } else {
            rows.push(crate::schema::HarmonyStyle {
                of: id.into(),
                major_seventh: None,
                minor: None,
                diminished: None,
                half_diminished: None,
                augmented: None,
                note_names: None,
            });
            rows.last_mut().expect("pushed row")
        };
        for i in changes {
            let (_, default, other) = STYLE_FIELDS[i];
            let value = Some(if style[i] { other } else { default }.to_owned());
            match i {
                0 => style_row.major_seventh = value,
                1 => style_row.minor = value,
                2 => style_row.diminished = value,
                3 => style_row.half_diminished = value,
                4 => style_row.augmented = value,
                _ => style_row.note_names = value,
            }
        }
    }
    row.text = None;
    ctx.notice(
        "equivalent_spelling",
        at,
        format_args!(
            "This text shows the chord in one of the styles of \"appearance\". The canonical form \
             writes the style and not the text."
        ),
    );
}

/// The notice of brackets that are written as characters.
const BRACKETS: &str =
    "These brackets are around the whole text. The canonical form writes them as \
                        \"bracketed\" in \"appearance\".";

fn omit_auto(text: &mut Option<String>) {
    if text.as_deref() == Some("${auto}") {
        *text = None;
    }
}

fn strip(
    value: &mut String,
    at: &str,
    ctx: &mut Context<'_>,
    set: impl FnOnce(&str, &mut Context<'_>) -> bool,
) {
    if !value.contains(['(', '[']) {
        return;
    }
    let Ok(mut text) = PrintedText::parse(value) else {
        return;
    };
    if let Some(shape) = text.take_brackets() {
        if set(shape, ctx) {
            *value = text.to_string();
            ctx.notice("equivalent_spelling", at, format_args!("{BRACKETS}"));
        }
    }
}

fn set<T>(
    table: &mut Option<Vec<T>>,
    name: &'static str,
    matches: impl Fn(&T) -> bool,
    new: T,
    bracket: impl Fn(&mut T) -> &mut Option<String>,
    shape: &str,
    ctx: &mut Context<'_>,
) -> bool {
    let rows = table.get_or_insert_with(|| {
        ctx.appearance_order.push(name.into());
        Vec::new()
    });
    let row = if let Some(i) = rows.iter().position(matches) {
        &mut rows[i]
    } else {
        rows.push(new);
        rows.last_mut().unwrap()
    };
    let bracket = bracket(row);
    if bracket.is_some() {
        return false;
    }
    *bracket = Some(shape.into());
    true
}
