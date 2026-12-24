//! The record types of a MuJSON score file.
//!
//! There is one Rust type per record kind of the specification; [`Document`]
//! is the whole file. Field names are the JSON field names and fields are
//! declared in canonical order. An optional field is an `Option` and is `None`
//! when the file does not write it. A reference to another record is its name
//! (a `String`); a record's own `id` is an `Option<String>`. String vocabularies
//! are enums whose variants document their JSON spelling.
//!
//! A program can build a [`Document`] and pass it to [`check`](crate::check) to
//! obtain a checked [`Score`](crate::Score).
use crate::decode::{self, Context, Result, Wire};
use crate::names::{Kinds, RecordKind};
use crate::path::Path;
use serde::{Deserialize, Serialize};
use serde_json::Value;

macro_rules! record_class {
    (Appearance) => {
        crate::order::RecordClass::Appearance
    };
    (Barline) => {
        crate::order::RecordClass::Barline
    };
    (Chord) => {
        crate::order::RecordClass::Chord
    };
    (Clef) => {
        crate::order::RecordClass::Clef
    };
    (CountedEnding) => {
        crate::order::RecordClass::CountedEnding
    };
    (Document) => {
        crate::order::RecordClass::Document
    };
    (Dynamic) => {
        crate::order::RecordClass::Dynamic
    };
    (Figure) => {
        crate::order::RecordClass::Figure
    };
    (FiguredBass) => {
        crate::order::RecordClass::FiguredBass
    };
    (GlobalStyle) => {
        crate::order::RecordClass::GlobalStyle
    };
    (GraceChord) => {
        crate::order::RecordClass::GraceChord
    };
    (GraceNote) => {
        crate::order::RecordClass::GraceNote
    };
    (Hairpin) => {
        crate::order::RecordClass::Hairpin
    };
    (Harmony) => {
        crate::order::RecordClass::Harmony
    };
    (Head) => {
        crate::order::RecordClass::Head
    };
    (Jump) => {
        crate::order::RecordClass::Jump
    };
    (LyricLine) => {
        crate::order::RecordClass::LyricLine
    };
    (MarkStyle) => {
        crate::order::RecordClass::MarkStyle
    };
    (Measure) => {
        crate::order::RecordClass::Measure
    };
    (Music) => {
        crate::order::RecordClass::Music
    };
    (Note) => {
        crate::order::RecordClass::Note
    };
    (OmissionHeads) => {
        crate::order::RecordClass::OmissionHeads
    };
    (OmissionRange) => {
        crate::order::RecordClass::OmissionRange
    };
    (OssiaStyle) => {
        crate::order::RecordClass::OssiaStyle
    };
    (PartStyle) => {
        crate::order::RecordClass::PartStyle
    };
    (Rehearsal) => {
        crate::order::RecordClass::Rehearsal
    };
    (Repeat) => {
        crate::order::RecordClass::Repeat
    };
    (Syllable) => {
        crate::order::RecordClass::Syllable
    };
    (Tempo) => {
        crate::order::RecordClass::Tempo
    };
    (TextDirection) => {
        crate::order::RecordClass::TextDirection
    };
    ($other:ident) => {
        crate::order::RecordClass::Ordinary
    };
}

// The descriptions of the fields that mean the same in every record that has them. A record that
// needs other words writes a doc comment at the field; a field with neither does not compile.
macro_rules! common_field {
    (id default) => { "The name of the record, unique in the score; other records and files refer to it." };
    (r#type) => { "The written value, such as `4` for a quarter note." };
    (dots default) => { "The number of augmentation dots." };
    (times default) => { "The passes on which this applies, counted in the repeat around it; omitted, by rule `pass_set_times`." };
    (of default) => { "The first and last measure of the repeat whose passes `times` counts; omitted, by rule `pass_set_of`." };
    (at default) => { "The cut in the measure: an offset in quarter notes such as `3/2`, or `end`." };
    (fingering default) => { "The fingering: digits, joined by hyphens for a change of finger, separated by spaces." };
    (graces default) => { "The grace notes played before the item." };
    (tail_graces default) => { "The grace notes played after the item." };
    (after_graces default) => { "Whether the sign applies after the grace notes at its cut." };
    (accidental default) => { "The accidental printed for the upper auxiliary note." };
    (lower_accidental default) => { "The accidental printed for the lower auxiliary note." };
    (color default) => { "The colour, `#RRGGBB` or `#AARRGGBB`; omitted, the usual one." };
    (size default) => { "The size relative to the base size of the graphic; omitted, the usual one." };
    (font default) => { "The font of the text." };
    (enclosure default) => { "The shape around the text." };
    (bracketed default) => { "The brackets around the printed object; omitted, none." };
    (language default) => { "The language of the text, a BCP 47 tag." };
    (alignment default) => { "The horizontal alignment of the text; omitted, left, but right for a route text at the end of a measure." };
    (smufl default) => { "The SMuFL name of a synonym of the default glyph." };
    (with_natural default) => { "Whether a natural is printed with the accidental." };
    (order default) => { "The rank on its side, counted from 1 next to the head or staff; omitted, by rule `stacking_order`." };
    (line_type default) => { "The stroke of the line; omitted, the usual one of its kind." };
    (dash_length default) => { "The length of the dashes; omitted, left to layout." };
    (space_length default) => { "The length of the gaps between dashes; omitted, left to layout." };
    (segments default) => { "The points where the span is continued in print, for example at a line break." };
    (stem_policy default) => { "The direction of the stems without a choice of their own: by rule `stem_direction`, or all up or down." };
    (beam_policy default) => { "Whether there are default beams, or only the explicit ones." };
    (harmony_style default) => { "The style of the chord symbols." };
    (tuplet_bracket_shape default) => { "The shape of the tuplet brackets." };
    (pedal_style default) => { "How pedals are printed: with signs, with a bracket, or with both." };
    (pedal_print_release default) => { "Whether the release of a pedal is printed." };
    (multi_rest default) => { "Whether consecutive empty measures are printed as one rest." };
    (major_seventh default) => { "The sign for a major seventh." };
    (minor default) => { "The sign for a minor chord." };
    (diminished default) => { "The sign for a diminished chord." };
    (half_diminished default) => { "The sign for a half-diminished chord." };
    (augmented default) => { "The sign for an augmented chord." };
    (note_names default) => { "How root and bass are named." };
    ($field:ident $($optional:ident)?) => {
        compile_error!(concat!("The field `", stringify!($field), "` needs a doc comment"))
    };
}

// The doc comments of a record and its fields are also the descriptions in the JSON Schema.
macro_rules! record {
    ($(#[doc = $record_doc:literal])+ $(#[derive($($derive:ident),+)])? $name:ident, $layout:literal $(, $kind:ident)? {
        $($(#[doc = $doc:literal])* $(#[serde($($serde:tt)*)])* $field:ident $([$optional:ident])?: $type:ty $(=> $($rule:expr),+)?;)*
    }) => {
        $(#[doc = $record_doc])+
        #[doc = ""]
        #[doc = concat!(
            "The `", stringify!($name), "` record. ",
            "Fields are named as in the file and declared in canonical order."
        )]
        $(#[derive($($derive),+)])?
        #[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
        #[serde(deny_unknown_fields, rename = $layout)]
        pub struct $name {
            $(
                #[doc = concat!("Field `", record!(@field $field), "`." $(, record!(@optional $optional))?)]
                #[doc = ""]
                #[doc = record!(@describe $field [$($optional)?] $($doc)*)]
                $(#[serde($($serde)*)])*
                $(#[serde($optional, skip_serializing_if = "Option::is_none")])?
                pub $field: $type,
            )*
        }

        impl Wire for $name {
            const FIELDS: &'static [&'static str] = &[$(record!(@field $field)),*];
            const OWN: Kinds = Kinds::NONE $(.and(Kinds::of(RecordKind::$kind)))?;
            const KINDS: Kinds = Self::OWN $(.and(<$type as Wire>::KINDS))*;

            fn compact_len(&self) -> usize {
                decode::object_len([$(
                    (record!(@present self.$field $($optional)?))
                        .then(|| (record!(@field $field).len() + 2, <$type as Wire>::compact_len(&self.$field))),
                )*].into_iter().flatten())
            }

            fn has_field(&self, field: &str) -> bool {
                match field {
                    $(record!(@field $field) => record!(@present self.$field $($optional)?),)*
                    _ => false,
                }
            }

            fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
                let fields = decode::object(value, path)?;
                let kind = None $(.or(Some(RecordKind::$kind)))?;
                let class = record_class!($name);
                let previous = crate::order::enter(class, fields, ctx);
                let result = (|| {
                    let before = ctx.errors();
                    let mut original = None;
                    if fields.keys().all(|key| Self::FIELDS.contains(&key.as_str())) {
                        original = decode::written_order(fields, Self::FIELDS);
                    } else {
                        decode::unknown_fields::<Self>(fields, path, ctx);
                    }
                    crate::appearance::check_source_row(fields, path)?;
                    crate::order::required_content(class, fields, path)?;
                    let declared = decode::declare(fields, kind, path, ctx);
                    let declared = ctx.attempt(declared).is_some();
                    $({
                        const FIELD: decode::Field = decode::Field {
                            name: record!(@field $field),
                            about: record!(@describe $field [$($optional)?] $($doc)*),
                        };
                        let result = decode::field::<$type>(fields, &FIELD, &[$($($rule),+)?], path, ctx);
                        ctx.attempt(result);
                    })*
                    // These checks compare the fields, so they need all of them.
                    if ctx.errors() == before {
                        crate::order::record(class, fields, path, ctx)?;
                        decode::field_order::<Self>(fields, original, class, path, ctx);
                    }
                    if ctx.errors() != before {
                        decode::doubt_record::<Self>(fields, declared, path, ctx);
                    }
                    Ok(())
                })();
                crate::order::leave(previous, ctx);
                result
            }
        }

        #[cfg(test)]
        impl crate::json_schema::Describe for $name {
            fn describe(schema: &mut crate::json_schema::Schema) -> Value {
                schema.record(stringify!($name), $layout, concat!($($record_doc),+), |schema| {
                    vec![$(crate::json_schema::Field {
                        name: record!(@field $field),
                        description: record!(@describe $field [$($optional)?] $($doc)*),
                        required: !<$type as Wire>::OPTIONAL,
                        item_per_line: stringify!($($($serde)*)*).contains("layout::"),
                        value: <$type as crate::json_schema::Describe>::describe(schema),
                        rules: vec![$($($rule),+)?],
                    }),*]
                })
            }
        }
    };
    (@describe $field:ident [$($optional:ident)?] $($doc:literal)+) => { concat!($($doc),+) };
    (@describe $field:ident [$($optional:ident)?]) => { common_field!($field $($optional)?) };
    (@optional default) => { " Optional: `None` when the field is not written." };
    (@present $value:expr) => {true};
    (@present $self:ident.$field:ident $optional:ident) => {$self.$field.is_some()};
    (@field r#type) => { "type" };
    (@field $field:ident) => { stringify!($field) };
}

// Keep the checked JSON vocabulary, Serde spelling and Rust variants together.
macro_rules! wire_enum {
    ($(#[$enum_attr:meta])* $name:ident, $code:expr, {$($(#[$attr:meta])* $variant:ident => $text:literal),+ $(,)?}) => {
        #[doc = concat!("The `", stringify!($name), "` vocabulary: a string value in the file.")]
        #[doc = ""]
        $(#[$enum_attr])*
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
        pub enum $name {
            $(#[doc = concat!("`\"", $text, "\"`")] $(#[$attr])* #[serde(rename = $text)] $variant),+
        }

        impl $name {
            pub(crate) const WORDS: &'static [&'static str] = &[$($text),+];

            /// The value as written in the file.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
        }

        impl std::str::FromStr for $name {
            type Err = ();
            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                match value { $($text => Ok(Self::$variant),)+ _ => Err(()) }
            }
        }

        impl Wire for $name {
            const WORDS: &'static [&'static str] = Self::WORDS;

            fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
                Self::process_field(value, path, ctx, None)
            }

            fn process_field(value: &mut Value, path: &Path, ctx: &mut Context<'_>, vocabulary: Option<&'static str>) -> Result<()> {
                String::process(value, path, ctx)?;
                value.as_str().and_then(|value| value.parse::<Self>().ok())
                    .ok_or_else(|| crate::scalar::not_allowed(vocabulary.unwrap_or($code), path, value, Self::WORDS))?;
                Ok(())
            }

            fn compact_len(&self) -> usize {
                self.as_str().len() + 2
            }
        }

        #[cfg(test)]
        impl crate::json_schema::Describe for $name {
            fn describe(schema: &mut crate::json_schema::Schema) -> Value {
                schema.vocabulary(stringify!($name), Self::WORDS)
            }
        }
    };
}

mod vocabulary;
pub use vocabulary::*;

mod appearance;
mod content;
mod items;
mod relations;
mod tables;

pub use appearance::*;
pub use content::*;
pub use items::*;
pub use relations::*;
pub use tables::NamedRows;

mod rhythm;
pub(crate) use rhythm::{HeadRecord, RhythmicRecord};

mod indications;
pub(crate) use indications::IndicationKind;

mod positions;
