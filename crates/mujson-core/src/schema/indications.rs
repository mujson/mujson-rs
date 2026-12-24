use super::*;

wire_enum!(#[derive(Default)] IndicationKind, crate::codes::INVALID_SCORE, {
    Rehearsal => "rehearsal",
    Harmony => "harmony",
    FiguredBass => "figured_bass",
    Dynamic => "dynamic",
    #[default]
    Text => "text",
    Tempo => "tempo",
    Arpeggio => "arpeggio",
    Glissando => "glissando",
    Hairpin => "hairpin",
    HammerOn => "hammer_on",
    Line => "line",
    NonArpeggiate => "non_arpeggiate",
    OctaveLine => "octave_line",
    Pedal => "pedal",
    PullOff => "pull_off",
    Slide => "slide",
    Slur => "slur",
    Tie => "tie",
    Tremolo => "tremolo",
    VoiceLeading => "voice_leading",
    Target => "target",
    Jump => "jump",
    Barlines => "barlines",
});

impl IndicationKind {
    /// What a musician calls such a record.
    pub(crate) fn noun(self) -> String {
        match self {
            Self::NonArpeggiate => "non-arpeggio".into(),
            kind => kind.as_str().replace('_', " "),
        }
    }
}

impl std::fmt::Display for IndicationKind {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.as_str())
    }
}

/// A direction's common written fields. Individual kinds retain their own record types.
#[derive(Default)]
pub(crate) struct DirectionRecord<'a> {
    pub kind: IndicationKind,
    pub row: usize,
    pub id: Option<&'a str>,
    pub at: Option<&'a str>,
    pub scope: Option<&'a str>,
    pub staff: Option<&'a str>,
    pub text: Option<&'a str>,
    pub return_to: Option<&'a str>,
    pub figures: &'a [Figure],
    pub times: Option<&'a [u32]>,
    pub of: Option<&'a [String; 2]>,
}

impl Directions {
    pub(crate) fn records(&self) -> impl Iterator<Item = DirectionRecord<'_>> {
        macro_rules! table {
            ($kind:ident: $variant:ident, $row:ident $(, $field:ident: $value:expr)*) => {
                self.$kind.iter().flatten().enumerate().map(|(i, $row)| DirectionRecord {
                    kind: IndicationKind::$variant, row: i, id: $row.id.as_deref(),
                    at: $row.at.as_deref(), times: $row.times.as_deref(), of: $row.of.as_ref(),
                    $($field: $value,)* ..DirectionRecord::default()
                })
            };
        }
        table!(rehearsal: Rehearsal, row, text: Some(&row.text))
            .chain(table!(harmony: Harmony, row, staff: Some(&row.staff), text: row.text.as_deref()))
            .chain(table!(figured_bass: FiguredBass, row, staff: Some(&row.staff), figures: &row.figures))
            .chain(table!(dynamic: Dynamic, row, scope: row.scope.as_deref(),
                text: row.text.as_deref(), return_to: row.return_to.as_deref()))
            .chain(table!(text: Text, row, staff: Some(&row.staff), text: Some(&row.text)))
            .chain(
                table!(tempo: Tempo, row, text: row.text.as_deref(), return_to: row.return_to.as_deref()),
            )
    }
}

#[derive(Default)]
pub(crate) struct SpanRecord<'a> {
    pub kind: IndicationKind,
    pub row: usize,
    pub from: &'a str,
    pub to: Option<&'a str>,
    pub scope: Option<&'a str>,
    pub text: Option<&'a str>,
    pub times: Option<&'a [u32]>,
}

macro_rules! span_records {
    ($($kind:ident: $variant:ident, $row:ident, $from:expr $(, $field:ident: $value:expr)*;)*) => {
        impl Spans {
            pub(crate) fn records(&self) -> impl Iterator<Item = SpanRecord<'_>> {
                std::iter::empty()$(.chain(
                    self.$kind.iter().flatten().enumerate().map(|(i, $row)| SpanRecord {
                        kind: IndicationKind::$variant, row: i, from: $from, $($field: $value,)*
                        ..SpanRecord::default()
                    })
                ))*
            }

            pub(crate) fn record(&self, kind: IndicationKind, i: usize) -> Option<SpanRecord<'_>> {
                match kind {
                    $(IndicationKind::$variant => self.$kind.as_ref()?.get(i).map(|$row| SpanRecord {
                        kind: IndicationKind::$variant, row: i, from: $from, $($field: $value,)*
                        ..SpanRecord::default()
                    }),)*
                    _ => None,
                }
            }
        }
    };
}

span_records! {
    arpeggio: Arpeggio, row, &row.bottom, to: Some(&row.top);
    glissando: Glissando, row, &row.from, to: Some(&row.to), text: row.text.as_deref();
    hairpin: Hairpin, row, &row.from, to: Some(&row.to), scope: row.scope.as_deref(), times: row.times.as_deref();
    hammer_on: HammerOn, row, &row.from, to: Some(&row.to), text: row.text.as_deref();
    line: Line, row, &row.from, to: Some(&row.to), text: row.text.as_deref(), scope: row.scope.as_deref();
    non_arpeggiate: NonArpeggiate, row, &row.bottom, to: Some(&row.top);
    octave_line: OctaveLine, row, &row.from, to: Some(&row.to), text: row.text.as_deref(), scope: Some(&row.staff);
    pedal: Pedal, row, &row.from, to: Some(&row.to);
    pull_off: PullOff, row, &row.from, to: Some(&row.to), text: row.text.as_deref();
    slide: Slide, row, &row.from, to: Some(&row.to), text: row.text.as_deref();
    slur: Slur, row, &row.from, to: Some(&row.to);
    tie: Tie, row, &row.from, to: Some(&row.to);
    tremolo: Tremolo, row, &row.from, to: row.to.as_deref();
    voice_leading: VoiceLeading, row, &row.from, to: Some(&row.to);
}
