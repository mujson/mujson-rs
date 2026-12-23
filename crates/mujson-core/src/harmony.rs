//! The written chord-symbol grammar and its canonical spelling.
use std::fmt;

macro_rules! qualities {
    ($($kind:ident => ($suffix:literal, [$($tone:tt),+])),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum ChordQuality { $($kind),+ }
        impl ChordQuality {
            pub(crate) const ALL: &[Self] = &[$(Self::$kind),+];
            fn tones(self) -> &'static [(usize, i16)] {
                match self { $(Self::$kind => &[$($tone),+]),+ }
            }
            pub(crate) fn suffix(self) -> &'static str {
                match self { $(Self::$kind => $suffix),+ }
            }
        }
    };
}

qualities!(
    Major => ("", [(1, 0), (3, 4), (5, 7)]),
    Minor => ("m", [(1, 0), (3, 3), (5, 7)]),
    Augmented => ("aug", [(1, 0), (3, 4), (5, 8)]),
    Diminished => ("dim", [(1, 0), (3, 3), (5, 6)]),
    Dominant => ("7", [(1, 0), (3, 4), (5, 7), (7, 10)]),
    MajorSeventh => ("maj7", [(1, 0), (3, 4), (5, 7), (7, 11)]),
    MinorSeventh => ("m7", [(1, 0), (3, 3), (5, 7), (7, 10)]),
    DiminishedSeventh => ("dim7", [(1, 0), (3, 3), (5, 6), (7, 9)]),
    AugmentedSeventh => ("aug7", [(1, 0), (3, 4), (5, 8), (7, 10)]),
    HalfDiminished => ("m7b5", [(1, 0), (3, 3), (5, 6), (7, 10)]),
    MinorMajorSeventh => ("mMaj7", [(1, 0), (3, 3), (5, 7), (7, 11)]),
    MajorSixth => ("6", [(1, 0), (3, 4), (5, 7), (6, 9)]),
    MinorSixth => ("m6", [(1, 0), (3, 3), (5, 7), (6, 9)]),
    DominantNinth => ("9", [(1, 0), (3, 4), (5, 7), (7, 10), (9, 14)]),
    MajorNinth => ("maj9", [(1, 0), (3, 4), (5, 7), (7, 11), (9, 14)]),
    MinorNinth => ("m9", [(1, 0), (3, 3), (5, 7), (7, 10), (9, 14)]),
    DominantEleventh => ("11", [(1, 0), (3, 4), (5, 7), (7, 10), (9, 14), (11, 17)]),
    MajorEleventh => ("maj11", [(1, 0), (3, 4), (5, 7), (7, 11), (9, 14), (11, 17)]),
    MinorEleventh => ("m11", [(1, 0), (3, 3), (5, 7), (7, 10), (9, 14), (11, 17)]),
    DominantThirteenth => ("13", [(1, 0), (3, 4), (5, 7), (7, 10), (9, 14), (11, 17), (13, 21)]),
    MajorThirteenth => ("maj13", [(1, 0), (3, 4), (5, 7), (7, 11), (9, 14), (11, 17), (13, 21)]),
    MinorThirteenth => ("m13", [(1, 0), (3, 3), (5, 7), (7, 10), (9, 14), (11, 17), (13, 21)]),
    SuspendedSecond => ("sus2", [(1, 0), (2, 2), (5, 7)]),
    SuspendedFourth => ("sus4", [(1, 0), (4, 5), (5, 7)]),
    Power => ("5", [(1, 0), (5, 7)]),
);

/// Other accepted spellings of a quality, with its canonical suffix (core, Section 9.4). Beside
/// these, the `m` of a minor quality may be written `-` or `min`.
pub(crate) const QUALITY_SPELLINGS: [(&str, &str); 21] = [
    ("M", ""),
    ("maj", ""),
    ("+", "aug"),
    ("+7", "aug7"),
    ("°", "dim"),
    ("o", "dim"),
    ("°7", "dim7"),
    ("o7", "dim7"),
    ("ø", "m7b5"),
    ("ø7", "m7b5"),
    ("Δ", "maj7"),
    ("Δ7", "maj7"),
    ("M7", "maj7"),
    ("mΔ", "mMaj7"),
    ("-Δ", "mMaj7"),
    ("mΔ7", "mMaj7"),
    ("-Δ7", "mMaj7"),
    ("Δ9", "maj9"),
    ("Δ11", "maj11"),
    ("Δ13", "maj13"),
    ("sus", "sus4"),
];

impl ChordQuality {
    /// Whether the `m` that begins the quality means minor.
    pub(crate) fn minor(self) -> bool {
        self.suffix().starts_with('m') && !self.suffix().starts_with("maj")
    }

    fn from_suffix(suffix: &str) -> Option<Self> {
        let suffix = QUALITY_SPELLINGS
            .iter()
            .find_map(|&(spelling, canonical)| (spelling == suffix).then_some(canonical))
            .unwrap_or(suffix);
        let mut qualities = Self::ALL.iter().copied();
        match suffix.strip_prefix('-').or(suffix.strip_prefix("min")) {
            Some(rest) => qualities.find(|q| q.minor() && q.suffix()[1..] == *rest),
            None => qualities.find(|q| q.suffix() == suffix),
        }
    }
}

const LETTERS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
pub(crate) const SOLFEGE: [&str; 7] = ["Do", "Re", "Mi", "Fa", "Sol", "La", "Si"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChordPitch {
    step: usize,
    alter: i8,
}
impl ChordPitch {
    fn letter(self) -> char {
        LETTERS[self.step]
    }
    fn splits(text: &str) -> impl Iterator<Item = (Self, &str)> {
        let solfege = SOLFEGE
            .iter()
            .enumerate()
            .find_map(|(step, word)| Some((step, text.strip_prefix(word)?)));
        let letter = text.chars().next().and_then(|first| {
            let step = LETTERS
                .iter()
                .position(|&letter| letter == first.to_ascii_uppercase())?;
            Some((step, &text[first.len_utf8()..]))
        });
        solfege.into_iter().chain(letter).map(|(step, tail)| {
            let (alter, rest) = split_alter(tail);
            (Self { step, alter }, rest)
        })
    }
    fn rendered(self) -> String {
        format!(
            "{}{}",
            self.letter(),
            crate::accidental_spelling(i32::from(self.alter)).expect("checked chord alteration")
        )
    }
}

/// The accepted spellings of an accidental, the double ones first.
pub(crate) const ACCIDENTAL_SPELLINGS: [(&str, i8); 10] = [
    ("##", 2),
    ("♯♯", 2),
    ("𝄪", 2),
    ("bb", -2),
    ("♭♭", -2),
    ("𝄫", -2),
    ("#", 1),
    ("♯", 1),
    ("b", -1),
    ("♭", -1),
];

fn split_alter(text: &str) -> (i8, &str) {
    for (prefix, alter) in ACCIDENTAL_SPELLINGS {
        if let Some(rest) = text.strip_prefix(prefix) {
            return (alter, rest);
        }
    }
    (0, text)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ChordAdjustment {
    Alter,
    Add,
    Omit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ChordModifier {
    degree: u8,
    adjustment: ChordAdjustment,
    alter: i8,
}
impl ChordModifier {
    pub(crate) fn new(degree: u8, adjustment: ChordAdjustment, alter: i8) -> Option<Self> {
        ((1..=99).contains(&degree)
            && (-2..=2).contains(&alter)
            && (adjustment != ChordAdjustment::Alter || alter != 0)
            && (adjustment != ChordAdjustment::Omit || alter == 0))
            .then_some(Self {
                degree,
                adjustment,
                alter,
            })
    }

    fn parse(text: &str) -> Option<Self> {
        let (adjustment, value) = if let Some(rest) = text.strip_prefix("add") {
            (ChordAdjustment::Add, rest)
        } else if let Some(rest) = text
            .strip_prefix("omit")
            .or_else(|| text.strip_prefix("no"))
        {
            (ChordAdjustment::Omit, rest)
        } else {
            (ChordAdjustment::Alter, text)
        };
        let (alter, value) = split_alter(value);
        // A degree is 1 to 99 in decimal digits without a leading zero.
        if value.is_empty()
            || value.len() > 2
            || value.starts_with('0')
            || !value.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        Self::new(value.parse().ok()?, adjustment, alter)
    }
}
impl fmt::Display for ChordModifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = match self.adjustment {
            ChordAdjustment::Alter => "",
            ChordAdjustment::Add => "add",
            ChordAdjustment::Omit => "omit",
        };
        let accidental =
            crate::accidental_spelling(i32::from(self.alter)).expect("checked chord alteration");
        write!(f, "{prefix}{accidental}{}", self.degree)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub(crate) root: ChordPitch,
    pub(crate) quality: ChordQuality,
    modifiers: Vec<ChordModifier>,
    pub(crate) bass: Option<ChordPitch>,
}
impl Chord {
    pub(crate) fn new(
        root: ChordPitch,
        quality: ChordQuality,
        mut modifiers: Vec<ChordModifier>,
        bass: Option<ChordPitch>,
    ) -> Option<Self> {
        modifiers.sort_unstable();
        // An omission sorts last in its degree, so a conflict with it is between neighbours.
        if modifiers.windows(2).any(|pair| {
            pair[0] == pair[1]
                || pair[0].degree == pair[1].degree && pair[1].adjustment == ChordAdjustment::Omit
        }) {
            return None;
        }
        Some(Self {
            root,
            quality,
            modifiers,
            bass,
        })
    }
    pub(crate) fn invert(&mut self, inversion: usize) -> Option<()> {
        if inversion == 0 || self.bass.is_some() {
            return Some(());
        }
        let &(degree, semitones) = self.quality.tones().get(inversion)?;
        let index = self.root.step + degree - 1;
        let step = index % LETTERS.len();
        let wanted = crate::Pitch::natural_semitones(self.root.step as i16)
            + i32::from(self.root.alter)
            + i32::from(semitones);
        let natural = crate::Pitch::natural_semitones(index as i16);
        let alter = i8::try_from(wanted - natural)
            .ok()
            .filter(|v| (-2..=2).contains(v))?;
        self.bass = Some(ChordPitch { step, alter });
        Some(())
    }
    pub(crate) fn modifier_suffix(&self) -> String {
        if self.modifiers.is_empty() {
            return String::new();
        }
        let modifiers = self
            .modifiers
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        format!("({})", modifiers.join(","))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChordSymbol {
    Noc,
    Chord(Chord),
}

impl ChordSymbol {
    pub(crate) fn admits_style(&self, field: &str) -> bool {
        let Self::Chord(chord) = self else {
            return false;
        };
        let suffix = chord.quality.suffix();
        match field {
            "major_seventh" => suffix.contains("maj") || suffix.contains("Maj"),
            "minor" => chord.quality.minor() && chord.quality != ChordQuality::HalfDiminished,
            "diminished" => suffix.starts_with("dim"),
            "half_diminished" => chord.quality == ChordQuality::HalfDiminished,
            "augmented" => suffix.starts_with("aug"),
            "note_names" => true,
            _ => false,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if matches!(value, "N.C." | "NC" | "N.C") {
            return Some(Self::Noc);
        }
        let (value, bass) = value
            .split_once('/')
            .map_or((value, None), |(chord, bass)| (chord, Some(bass)));
        let basses = if let Some(bass) = bass {
            ChordPitch::splits(bass)
                .filter_map(|(pitch, rest)| rest.is_empty().then_some(Some(pitch)))
                .collect::<Vec<_>>()
        } else {
            vec![None]
        };
        let (head, modifiers) = if let Some((head, modifiers)) = value.split_once('(') {
            let modifiers = modifiers
                .strip_suffix(')')?
                .split(',')
                .map(|modifier| ChordModifier::parse(modifier.trim()))
                .collect::<Option<Vec<_>>>()?;
            (head, modifiers)
        } else {
            (value, vec![])
        };
        let mut reading = None;
        for (root, suffix) in ChordPitch::splits(head) {
            let Some(quality) = ChordQuality::from_suffix(suffix) else {
                continue;
            };
            for &bass in &basses {
                if let Some(chord) = Chord::new(root, quality, modifiers.clone(), bass) {
                    if reading.as_ref().is_some_and(|earlier| earlier != &chord) {
                        return None;
                    }
                    reading = Some(chord);
                }
            }
        }
        reading.map(Self::Chord)
    }
}

/// The style fields of a chord symbol, each with its default and its other value.
pub(crate) const STYLE_FIELDS: [(&str, &str, &str); 6] = [
    ("major_seventh", "maj7", "triangle"),
    ("minor", "m", "minus"),
    ("diminished", "dim", "circle"),
    ("half_diminished", "m7b5", "slashed_circle"),
    ("augmented", "aug", "plus"),
    ("note_names", "letters", "solfege"),
];

impl ChordSymbol {
    /// The text a chord-symbol style prints, one flag per [`STYLE_FIELDS`]
    /// entry (`true` for the other value). Fields that do not apply to the
    /// chord change nothing.
    pub(crate) fn printed(&self, style: [bool; 6]) -> String {
        let Self::Chord(chord) = self else {
            return "N.C.".into();
        };
        let set = |i: usize| style[i] && self.admits_style(STYLE_FIELDS[i].0);
        let mut suffix = chord.quality.suffix().to_owned();
        if set(0) {
            suffix = suffix.replace("maj", "\u{394}").replace("Maj", "\u{394}");
        }
        if set(1) {
            suffix.replace_range(..1, "-");
        }
        if set(2) {
            suffix.replace_range(..3, "\u{b0}");
        }
        if set(3) {
            suffix = "\u{f8}7".into();
        }
        if set(4) {
            suffix.replace_range(..3, "+");
        }
        let name = |pitch: ChordPitch| {
            let accidental = crate::accidental_spelling(i32::from(pitch.alter))
                .expect("checked chord alteration");
            if style[5] {
                format!("{}{accidental}", SOLFEGE[pitch.step])
            } else {
                format!("{}{accidental}", pitch.letter())
            }
        };
        let mut text = format!("{}{suffix}{}", name(chord.root), chord.modifier_suffix());
        if let Some(bass) = chord.bass {
            text.push('/');
            text.push_str(&name(bass));
        }
        text
    }
}

impl fmt::Display for ChordSymbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Chord(chord) = self else {
            return f.write_str("N.C.");
        };
        write!(
            f,
            "{}{}{}",
            chord.root.rendered(),
            chord.quality.suffix(),
            chord.modifier_suffix()
        )?;
        if let Some(bass) = chord.bass {
            write!(f, "/{}", bass.rendered())?;
        }
        Ok(())
    }
}
