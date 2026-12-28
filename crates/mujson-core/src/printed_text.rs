//! The shared syntax for printed characters, emphasis and named music glyphs.
use crate::codes::*;
use crate::message;
use crate::similar::Search;
use std::fmt;
use std::sync::OnceLock;

const MAX_TEXT_BYTES: usize = 4096;
const TOO_LONG: &str = "The printed text is longer than 4096 bytes";

/// The emphasis of a run of printed text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Emphasis {
    /// No emphasis.
    #[default]
    Plain,
    /// `*italic*`
    Italic,
    /// `**bold**`
    Bold,
    /// `***bold italic***`
    BoldItalic,
}

impl Emphasis {
    fn delimiter(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Italic => "*",
            Self::Bold => "**",
            Self::BoldItalic => "***",
        }
    }
}

/// A named music glyph of the bundled SMuFL registry, written `${name}` in printed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintedGlyph {
    /// The SMuFL glyph name, such as `dynamicForte`.
    pub name: &'static str,
    /// The glyph's code point in the SMuFL private use area.
    pub codepoint: char,
}

fn glyphs() -> &'static std::collections::BTreeMap<&'static str, PrintedGlyph> {
    static GLYPHS: OnceLock<std::collections::BTreeMap<&str, PrintedGlyph>> = OnceLock::new();
    GLYPHS.get_or_init(|| {
        crate::smufl_glyphs::GLYPHS
            .iter()
            .map(|&(name, codepoint)| {
                let codepoint = char::from_u32(codepoint).expect("valid SMuFL codepoint");
                (name, PrintedGlyph { name, codepoint })
            })
            .collect()
    })
}

/// Look up a glyph by its exact SMuFL name.
pub fn printed_glyph(name: &str) -> Option<PrintedGlyph> {
    glyphs().get(name).copied()
}

/// Find the registry's canonical MusicXML glyph for a SMuFL codepoint.
pub fn printed_glyph_at(codepoint: char) -> Option<PrintedGlyph> {
    static CODEPOINTS: OnceLock<std::collections::BTreeMap<char, PrintedGlyph>> = OnceLock::new();
    CODEPOINTS
        .get_or_init(|| {
            glyphs()
                .values()
                .rev()
                .map(|glyph| (glyph.codepoint, *glyph))
                .collect()
        })
        .get(&codepoint)
        .copied()
}

/// Whether a character is in a Unicode private use area. Such characters may
/// appear in printed text only as named glyphs.
pub fn is_private_use(c: char) -> bool {
    matches!(c as u32, 0xe000..=0xf8ff | 0xf0000..=0xffffd | 0x100000..=0x10fffd)
}

/// One run of parsed printed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintRun {
    /// Literal characters with one emphasis.
    Text {
        /// The characters, with escapes resolved.
        text: String,
        /// The emphasis of the run.
        emphasis: Emphasis,
    },
    /// A named glyph, `${name}`.
    Glyph(PrintedGlyph),
    /// `${auto}`: the object's default printed text is inserted here.
    Auto,
}

/// Printed text parsed into runs: the syntax shared by every printed-text
/// field (emphasis with `*`, named glyphs and `${auto}` with `${...}`, escapes
/// `\*`, `$$` and `\\`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrintedText(Vec<PrintRun>);

/// Why a printed text is invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintedTextError {
    /// The diagnostic code, such as `INVALID_PRINTED_TEXT`.
    pub code: &'static str,
    /// Byte offset in the text where the problem was found.
    pub byte: usize,
    /// Explanation for people.
    pub reason: &'static str,
}

/// The glyph whose name is nearest to an unknown one.
pub(crate) fn similar_glyph(name: &str, search: &mut Search) -> Option<&'static str> {
    search.nearest(name, glyphs().keys().copied())
}

impl PrintedTextError {
    /// The error with the part of the text it is about.
    pub(crate) fn explain(&self, source: &str) -> String {
        let rest = source.get(self.byte..).unwrap_or_default();
        if let Some(name) = self.unknown_glyph(source) {
            return format!("No glyph of SMuFL has the name {}.", message::quote(name));
        }
        if self.byte == 0 || rest.is_empty() || self.reason == TOO_LONG {
            return format!("{}.", self.reason);
        }
        format!("{}, at {}.", self.reason, message::quote(rest))
    }

    /// The name in the text that no glyph has.
    pub(crate) fn unknown_glyph<'a>(&self, source: &'a str) -> Option<&'a str> {
        let rest = source
            .get(self.byte..)
            .filter(|_| self.code == UNKNOWN_PRINTED_GLYPH)?;
        rest.trim_start_matches("${").split('}').next()
    }

    fn invalid(byte: usize, reason: &'static str) -> Self {
        Self {
            code: INVALID_PRINTED_TEXT,
            byte,
            reason,
        }
    }
}

impl PrintedText {
    /// Parse printed text as written in the file.
    ///
    /// # Errors
    ///
    /// Fails on invalid syntax, unknown glyph names and text without visible content.
    pub fn parse(source: &str) -> Result<Self, PrintedTextError> {
        let result = Self::parse_unbounded(source)?;
        result.check_size(source)?;
        Ok(result)
    }

    /// Parse without the length limit, which a reader checks once on the
    /// final canonical spelling of the field.
    pub(crate) fn parse_unbounded(source: &str) -> Result<Self, PrintedTextError> {
        let mut pieces = Self::read(source, &[])?;
        let result = pieces.pop().expect("one uncut text");
        result.check_visible()?;
        Ok(result.tidy())
    }

    /// The byte limit applies to the canonical spelling, so that every text a
    /// reader accepts is written back as a text it accepts.
    pub(crate) fn check_size(&self, source: &str) -> Result<(), PrintedTextError> {
        if self.to_string().len() > MAX_TEXT_BYTES {
            return Err(PrintedTextError::invalid(
                MAX_TEXT_BYTES.min(source.len()),
                TOO_LONG,
            ));
        }
        Ok(())
    }

    /// The canonical pieces of a text written in pieces (presentation, Section
    /// 3.1). Each piece after the first begins with its first visible character
    /// and the emphasis opened there.
    pub(crate) fn spread(pieces: &[String]) -> Result<Vec<String>, PrintedTextError> {
        let cuts: Vec<_> = pieces
            .iter()
            .take(pieces.len().saturating_sub(1))
            .scan(0, |at, piece| {
                *at += piece.len();
                Some(*at)
            })
            .collect();
        let mut whole = Self::default();
        let mut first = Vec::new();
        let mut count = 0;
        for piece in Self::read(&pieces.concat(), &cuts)? {
            if piece.is_empty() {
                return Err(PrintedTextError::invalid(
                    0,
                    "A piece of the text shows nothing",
                ));
            }
            piece.check_visible()?;
            first.push(count);
            for run in piece.runs() {
                count += match run {
                    PrintRun::Text { text, .. } => {
                        text.chars().filter(|c| !c.is_whitespace()).count()
                    }
                    _ => 1,
                };
                whole.push_run(run);
            }
        }
        let (text, visible) = whole.tidy().spelled();
        let starts = first.iter().skip(1).map(|&i| visible[i]);
        let ends = starts.clone().chain([text.len()]);
        Ok([0]
            .into_iter()
            .chain(starts)
            .zip(ends)
            .map(|(from, to)| text[from..to].to_owned())
            .collect())
    }

    /// Remove one literal bracket pair enclosing all printed runs.
    pub fn take_brackets(&mut self) -> Option<&'static str> {
        let PrintRun::Text { text: first, .. } = self.0.first()? else {
            return None;
        };
        let PrintRun::Text { text: last, .. } = self.0.last()? else {
            return None;
        };
        let (open, close, shape) = match (first.chars().next(), last.chars().last()) {
            (Some('('), Some(')')) => ('(', ')', "round"),
            (Some('['), Some(']')) => ('[', ']', "square"),
            _ => return None,
        };
        let mut depth = 0;
        for (i, run) in self.0.iter().enumerate() {
            if let PrintRun::Text { text, .. } = run {
                for (offset, ch) in text.char_indices() {
                    if ch == open {
                        depth += 1;
                    }
                    if ch == close {
                        depth -= 1;
                        if depth == 0 && (i + 1 != self.0.len() || offset + 1 != text.len()) {
                            return None;
                        }
                    }
                }
            }
        }
        if depth != 0 {
            return None;
        }
        let mut inner = self.clone();
        if let Some(PrintRun::Text { text, .. }) = inner.0.first_mut() {
            text.remove(0);
        }
        if let Some(PrintRun::Text { text, .. }) = inner.0.last_mut() {
            text.pop();
        }
        inner.check_visible().ok()?;
        *self = inner.tidy();
        Some(shape)
    }

    /// The pieces of one text, whose emphasis goes on from piece to piece.
    fn read(source: &str, cuts: &[usize]) -> Result<Vec<Self>, PrintedTextError> {
        let mut input = source.char_indices().peekable();
        let mut result = Self::default();
        let mut emphasis = Emphasis::Plain;
        let mut opened = None;
        let mut body = false;
        let mut pieces = Vec::new();
        while let Some((byte, c)) = input.next() {
            if let Some(cut) = cuts.get(pieces.len()).filter(|cut| **cut <= byte) {
                if *cut < byte {
                    return Err(Self::split_token(*cut));
                }
                pieces.push(std::mem::take(&mut result));
            }
            let mut value = c;
            match c {
                '\\' => match input.next() {
                    Some((_, escaped @ ('*' | '\\'))) => value = escaped,
                    _ => {
                        return Err(PrintedTextError::invalid(
                            byte,
                            "Only a star or a second backslash may follow a backslash",
                        ))
                    }
                },
                '$' if input.next_if(|&(_, c)| c == '$').is_some() => {}
                '$' => {
                    if opened.is_some() {
                        return Err(PrintedTextError::invalid(
                            byte,
                            "The stars of an emphasis cannot enclose a glyph or ${auto}; close them before it",
                        ));
                    }
                    if input.next_if(|&(_, c)| c == '{').is_none() {
                        return Err(PrintedTextError::invalid(
                            byte,
                            "A dollar sign begins a glyph such as ${segno}; write $$ for the sign itself",
                        ));
                    }
                    let name_start = byte + 2;
                    let Some((end, _)) = input.find(|&(_, c)| c == '}') else {
                        return Err(PrintedTextError::invalid(
                            byte,
                            "The closing brace of ${ is missing",
                        ));
                    };
                    let name = &source[name_start..end];
                    if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                        return Err(PrintedTextError::invalid(
                            byte,
                            "Between ${ and } stands the name of a glyph, in letters and digits",
                        ));
                    }
                    let run = if name == "auto" {
                        PrintRun::Auto
                    } else {
                        PrintRun::Glyph(printed_glyph(name).ok_or(PrintedTextError {
                            code: UNKNOWN_PRINTED_GLYPH,
                            byte,
                            reason: "No glyph of SMuFL has this name",
                        })?)
                    };
                    result.0.push(run);
                    continue;
                }
                '*' => {
                    let mut count = 1;
                    while input.next_if(|&(_, c)| c == '*').is_some() {
                        count += 1;
                    }
                    let closing = emphasis.delimiter().len();
                    if closing > 0 {
                        if count < closing || !body {
                            return Err(PrintedTextError::invalid(
                                byte,
                                "These stars do not close the emphasis that is open, or it has no text",
                            ));
                        }
                        count -= closing;
                        // Between the signs that close one run and open the next.
                        if count > 0 && cuts.get(pieces.len()) == Some(&(byte + closing)) {
                            pieces.push(std::mem::take(&mut result));
                        }
                    }
                    emphasis = match count {
                        0 => Emphasis::Plain,
                        1 => Emphasis::Italic,
                        2 => Emphasis::Bold,
                        3 => Emphasis::BoldItalic,
                        _ => {
                            return Err(PrintedTextError::invalid(
                                byte + closing,
                                "An emphasis has one, two or three stars; write \\* for the sign itself",
                            ))
                        }
                    };
                    opened = (count != 0).then_some(byte + closing);
                    body = false;
                    continue;
                }
                '\r' => {
                    input.next_if(|&(_, c)| c == '\n');
                    value = '\n';
                }
                _ => {}
            }
            if !crate::text::xml_character(value) || is_private_use(value) {
                return Err(PrintedTextError::invalid(
                    byte,
                    "The text contains a control character or one for private use; write a glyph by its name, such as ${segno}",
                ));
            }
            result.push_text(value.encode_utf8(&mut [0; 4]), emphasis);
            body = true;
        }
        if let Some(byte) = opened {
            return Err(PrintedTextError::invalid(
                byte,
                "The stars that open an emphasis are not closed; write \\* for the sign itself",
            ));
        }
        pieces.push(result);
        if pieces.len() <= cuts.len() {
            return Err(Self::split_token(cuts[pieces.len() - 1]));
        }
        Ok(pieces)
    }

    fn split_token(byte: usize) -> PrintedTextError {
        PrintedTextError::invalid(
            byte,
            "The cut between two pieces is inside a sign of the text",
        )
    }

    /// The one spelling of an inscription. No blank stands at its two ends.
    /// Blanks between two visible characters share their emphasis; every other
    /// blank is plain, so that emphasis starts and ends at visible characters.
    pub fn tidy(self) -> Self {
        if self.is_tidy() {
            return self;
        }
        let mut result = Self::default();
        let mut blanks = String::new();
        for run in &self.0 {
            let (text, emphasis) = match run {
                PrintRun::Text { text, emphasis } => (text.as_str(), *emphasis),
                _ => ("", Emphasis::Plain),
            };
            let ink = text.trim_start();
            blanks.push_str(&text[..text.len() - ink.len()]);
            if ink.is_empty() && matches!(run, PrintRun::Text { .. }) {
                continue;
            }
            if let Some(before) = result.0.last() {
                let shared = matches!(before, PrintRun::Text { emphasis: e, .. } if *e == emphasis);
                let shared = if shared {
                    emphasis
                } else {
                    Emphasis::default()
                };
                result.push_text(&blanks, shared);
            }
            blanks.clear();
            if matches!(run, PrintRun::Text { .. }) {
                let word = ink.trim_end();
                result.push_text(word, emphasis);
                blanks.push_str(&ink[word.len()..]);
            } else {
                result.0.push(run.clone());
            }
        }
        result
    }

    fn is_tidy(&self) -> bool {
        let last = self.0.len().saturating_sub(1);
        self.0.iter().enumerate().all(|(index, run)| match run {
            PrintRun::Text { text, emphasis } => {
                let plain = *emphasis == Emphasis::Plain;
                let blank = text.trim().is_empty();
                !blank
                    && (plain && index > 0 || !text.starts_with(char::is_whitespace))
                    && (plain && index < last || !text.ends_with(char::is_whitespace))
            }
            _ => true,
        })
    }

    /// The written form of a tidy text, and where in it each glyph and each
    /// character other than white space begins, with the asterisks that open its run.
    fn spelled(&self) -> (String, Vec<usize>) {
        let mut result = String::new();
        let mut visible = Vec::new();
        for run in &self.0 {
            let mut start = result.len();
            match run {
                PrintRun::Text { text, emphasis } => {
                    let stars = emphasis.delimiter();
                    result.push_str(stars);
                    for c in text.chars() {
                        if !c.is_whitespace() {
                            visible.push(start);
                        }
                        match c {
                            '*' => result.push_str("\\*"),
                            '$' => result.push_str("$$"),
                            '\\' => result.push_str("\\\\"),
                            _ => result.push(c),
                        }
                        start = result.len();
                    }
                    result.push_str(stars);
                }
                PrintRun::Glyph(glyph) => {
                    visible.push(start);
                    result.push_str(&format!("${{{}}}", glyph.name));
                }
                PrintRun::Auto => {
                    visible.push(start);
                    result.push_str("${auto}");
                }
            }
        }
        (result, visible)
    }

    fn check_visible(&self) -> Result<(), PrintedTextError> {
        if !self.is_empty()
            && self
                .runs()
                .iter()
                .all(|run| matches!(run, PrintRun::Text { text, .. } if crate::text::blank(text)))
        {
            return Err(PrintedTextError::invalid(
                0,
                "The printed text shows nothing; write at least one visible character",
            ));
        }
        Ok(())
    }

    pub(crate) fn canonical_lyric(self) -> Self {
        let join = printed_glyph("lyricsElision").expect("registered lyric elision glyph");
        let mut result = Self::default();
        for run in self.0 {
            match run {
                PrintRun::Text { text, emphasis } => {
                    for (i, piece) in text.split('‿').enumerate() {
                        if i != 0 {
                            result.0.push(PrintRun::Glyph(join));
                        }
                        result.push_text(piece, emphasis);
                    }
                }
                PrintRun::Glyph(glyph)
                    if matches!(glyph.name, "lyricsElisionNarrow" | "lyricsElisionWide") =>
                {
                    result.0.push(PrintRun::Glyph(join));
                }
                run => result.0.push(run),
            }
        }
        result
    }

    /// The runs in written order.
    pub fn runs(&self) -> &[PrintRun] {
        &self.0
    }

    /// Whether there are no runs.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the text is exactly `${auto}`.
    pub fn is_auto(&self) -> bool {
        self.0 == [PrintRun::Auto]
    }

    /// Whether the text contains `${auto}`.
    pub fn has_auto(&self) -> bool {
        self.0.contains(&PrintRun::Auto)
    }

    /// Append one printed run, preserving its glyph or emphasis.
    pub fn push_run(&mut self, run: &PrintRun) {
        match run {
            PrintRun::Text { text, emphasis } => self.push_text(text, *emphasis),
            PrintRun::Glyph(glyph) => self.push_glyph(*glyph),
            PrintRun::Auto => self.0.push(PrintRun::Auto),
        }
    }

    /// Append a named glyph from the fixed registry.
    pub fn push_glyph(&mut self, glyph: PrintedGlyph) {
        self.0.push(PrintRun::Glyph(glyph));
    }

    /// Separators between printed glyphs do not require a body font.
    pub fn push_text(&mut self, text: &str, emphasis: Emphasis) {
        if text.is_empty() {
            return;
        }
        if let Some(PrintRun::Text {
            text: previous,
            emphasis: style,
        }) = self.0.last_mut()
        {
            if *style == emphasis {
                previous.push_str(text);
                return;
            }
        }
        self.0.push(PrintRun::Text {
            text: text.into(),
            emphasis,
        });
    }
}

impl fmt::Display for PrintedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.clone().tidy().spelled().0)
    }
}

// One table supplies the accepted dynamic values and their known printed glyph runs.
const DYNAMICS: &[(&str, &[&str])] = &[
    ("p", &["dynamicPiano"]),
    ("pp", &["dynamicPP"]),
    ("ppp", &["dynamicPPP"]),
    ("pppp", &["dynamicPPPP"]),
    ("ppppp", &["dynamicPPPPP"]),
    ("pppppp", &["dynamicPPPPPP"]),
    ("f", &["dynamicForte"]),
    ("ff", &["dynamicFF"]),
    ("fff", &["dynamicFFF"]),
    ("ffff", &["dynamicFFFF"]),
    ("fffff", &["dynamicFFFFF"]),
    ("ffffff", &["dynamicFFFFFF"]),
    ("mp", &["dynamicMP"]),
    ("mf", &["dynamicMF"]),
    ("fp", &["dynamicFortePiano"]),
    ("sf", &["dynamicSforzando1"]),
    ("sfp", &["dynamicSforzandoPiano"]),
    ("sfpp", &["dynamicSforzandoPianissimo"]),
    ("sfz", &["dynamicSforzato"]),
    ("sff", &["dynamicSforzando", "dynamicFF"]),
    ("sffz", &["dynamicSforzatoFF"]),
    ("sfff", &["dynamicSforzando", "dynamicFFF"]),
    ("sfffz", &["dynamicSforzando", "dynamicFFF", "dynamicZ"]),
    ("ffz", &["dynamicFF", "dynamicZ"]),
    ("ffp", &["dynamicFF", "dynamicPiano"]),
    ("sfzp", &["dynamicSforzatoPiano"]),
    ("rf", &["dynamicRinforzando1"]),
    ("rfz", &["dynamicRinforzando2"]),
    ("fz", &["dynamicForzando"]),
    ("n", &["dynamicNiente"]),
    ("pf", &["dynamicPiano", "dynamicForte"]),
];

pub(crate) fn ending_text_mismatch(text: &str, times: &[u32]) -> bool {
    let written = PrintedText::parse(text).expect("checked ending text");
    let mut characters = String::new();
    for run in written.runs() {
        let PrintRun::Text { text, .. } = run else {
            return false;
        };
        characters.push_str(text);
    }
    // The text is compared as text: a pass list of any size is spelled by
    // its digits, never parsed into a bounded integer.
    let numbers: Option<Vec<&str>> = characters
        .split(", ")
        .map(|entry| {
            entry.strip_suffix('.').filter(|digits| {
                !digits.is_empty()
                    && !digits.starts_with('0')
                    && digits.bytes().all(|b| b.is_ascii_digit())
            })
        })
        .collect();
    let ascending = numbers.as_ref().is_some_and(|numbers| {
        numbers
            .windows(2)
            .all(|pair| (pair[0].len(), pair[0]) < (pair[1].len(), pair[1]))
    });
    ascending && characters != ending_label(times)
}

/// The default text of a counted ending: its pass numbers (core, Section 11.2).
pub(crate) fn ending_label(times: impl IntoIterator<Item = impl fmt::Display>) -> String {
    let numbers = times.into_iter().map(|time| format!("{time}."));
    numbers.collect::<Vec<_>>().join(", ")
}

/// A label supplied by the kind of span or its octave sign.
pub enum SpanLabel {
    /// An unstyled letter.
    Letter(&'static str),
    /// A named musical sign.
    Glyph(&'static str),
}

/// The label printed when a span supplies no text (presentation, Section 6.3).
pub fn span_label(kind: &str, sign: Option<&str>) -> Option<SpanLabel> {
    match kind {
        "hammer_on" => Some(SpanLabel::Letter("H")),
        "pull_off" => Some(SpanLabel::Letter("P")),
        "octave_line" => Some(SpanLabel::Glyph(match sign? {
            "8va" => "ottavaAlta",
            "8vb" => "ottavaBassaVb",
            "15ma" => "quindicesimaAlta",
            "15mb" => "quindicesimaBassaMb",
            "22ma" => "ventiduesimaAlta",
            "22mb" => "ventiduesimaBassaMb",
            _ => return None,
        })),
        _ => None,
    }
}

/// The default words for a jump to a boundary of the score.
pub fn jump_label(to: &str) -> Option<&'static str> {
    match to {
        "start" => Some("D.C."),
        "end" => Some("Fine"),
        _ => None,
    }
}

/// Whether a jump's complete text is exactly `D.C.`, `D.S.` or `Fine` (in any
/// emphasis) and names another kind of destination than the jump's `to`.
pub(crate) fn route_text_mismatch(text: &str, to: &crate::schema::JumpDestination) -> bool {
    use crate::schema::{JumpDestination, ScoreBoundary};
    let Ok(written) = PrintedText::parse(text) else {
        return false;
    };
    let mut characters = String::new();
    for run in written.runs() {
        let PrintRun::Text { text, .. } = run else {
            return false;
        };
        characters.push_str(text);
    }
    let destination = match to {
        JumpDestination::Boundary(ScoreBoundary::Start) => "start",
        JumpDestination::Boundary(ScoreBoundary::End) => "end",
        JumpDestination::Target(_) => "target",
    };
    ["start", "end"]
        .into_iter()
        .any(|place| place != destination && jump_label(place) == Some(characters.as_str()))
        || characters == "D.S." && destination != "target"
}

/// The printed glyphs of a concrete dynamic value.
pub fn dynamic_glyphs(value: &str) -> Option<&'static [&'static str]> {
    DYNAMICS
        .iter()
        .find_map(|(name, glyphs)| (*name == value).then_some(*glyphs))
}

/// Concrete dynamic values and the glyph runs they print.
pub fn dynamic_symbols() -> &'static [(&'static str, &'static [&'static str])] {
    DYNAMICS
}

pub(crate) fn dynamic_mismatch(text: &PrintedText, value: &str) -> bool {
    let Some(expected) = dynamic_glyphs(value) else {
        return false;
    };
    let mut runs = text.runs().iter().peekable();
    while runs.peek().is_some() {
        let group: Vec<_> = runs
            .by_ref()
            .map_while(|run| match run {
                PrintRun::Glyph(glyph) => Some(glyph.name),
                _ => None,
            })
            .collect();
        if group.as_slice() != expected && DYNAMICS.iter().any(|(_, known)| *known == group) {
            return true;
        }
    }
    false
}
