//! MuseScore stores only differences from a text style on the object.
//! MuJSON has no score-wide font catalogue. Flatten the cascade before
//! deciding what belongs on the object and what belongs on a text run.
use super::*;
use mujson_core::{Emphasis, PrintRun, PrintedText};

#[derive(Clone, Default)]
pub(super) struct Face {
    pub side: Option<Placement>,
    pub flags: u8,
    // Preserve explicit resets in a sparse, user-defined style.
    flags_set: bool,
    color_set: bool,
    frame_set: bool,
    pub points: Option<f64>,
    pub first_points: Option<f64>,
    pub mixed: bool,
    pub color: Option<String>,
    pub enclosure: Option<String>,
    pub alignment: Option<String>,
    pub valign: Option<String>,
}

pub(super) fn color(ink: Xml<'_, '_>) -> Option<String> {
    let byte = |k| ink.attribute(k)?.parse::<u8>().ok();
    let rgb = format!("{:02X}{:02X}{:02X}", byte("r")?, byte("g")?, byte("b")?);
    match byte("a").unwrap_or(255) {
        0 => None,
        255 => Some(format!("#{rgb}")),
        a => Some(format!("#{a:02X}{rgb}")),
    }
}

pub(super) fn points(raw: &str) -> Option<f64> {
    raw.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.)
}

impl Face {
    fn set(&mut self, field: &str, n: Xml<'_, '_>) {
        let s = n.text().unwrap_or("").trim();
        match field {
            "Placement" | "placement" | "direction" => {
                self.side = match s {
                    "0" if field == "Placement" => Some(Placement::Above),
                    "1" if field == "Placement" => Some(Placement::Below),
                    _ => lines::side(Some(s)).or(self.side),
                };
            }
            "FontStyle" | "fontStyle" => {
                self.flags_set = true;
                self.flags = s.parse().unwrap_or(0)
            }
            "bold" | "italic" => {
                let bit = if field == "bold" { 1 } else { 2 };
                if matches!(s, "1" | "true") {
                    self.flags |= bit
                } else {
                    self.flags &= !bit
                }
            }
            "FontSize" | "fontSize" | "size" => self.points = points(s),
            "Color" | "color" => {
                self.color_set = true;
                self.color = color(n).filter(|s| s != "#000000")
            }
            "FrameType" | "frameType" => {
                self.frame_set = true;
                self.enclosure = match s {
                    "1" | "rectangle" => Some("rectangle".into()),
                    "2" | "circle" => Some("circle".into()),
                    _ => None,
                }
            }
            "Align" | "TextAlign" | "align" => {
                let (h, v) = s.split_once(',').unwrap_or((s, ""));
                self.alignment = matches!(h, "left" | "center" | "right").then(|| h.into());
                self.valign = matches!(v, "top" | "bottom").then(|| v.into());
            }
            _ => (),
        }
    }

    fn overlay(&mut self, named: &Self) {
        self.side = named.side.or(self.side);
        if named.flags_set {
            self.flags = named.flags
        }
        if named.color_set {
            self.color.clone_from(&named.color)
        }
        if named.frame_set {
            self.enclosure.clone_from(&named.enclosure)
        }
        self.points = named.points.or(self.points);
        if named.alignment.is_some() {
            self.alignment.clone_from(&named.alignment);
            self.valign.clone_from(&named.valign);
        }
    }

    pub fn is_plain(&self) -> bool {
        self.color.is_none() && self.enclosure.is_none() && self.font().is_none()
    }

    pub fn font(&self) -> Option<Font> {
        let weight = (self.flags & 1 != 0).then(|| "bold".into());
        let style = (self.flags & 2 != 0).then(|| "italic".into());
        let size = self
            .points
            .map(|pt| crate::common::words::relative_size(pt / 10.))
            .filter(|s| s != "medium");
        (weight.is_some() || style.is_some() || size.is_some()).then_some(Font {
            weight,
            style,
            size,
        })
    }

    pub fn span(self, style: &mut SpanStyle) {
        style.font = self.font();
        style.color = self.color;
        style.enclosure = self.enclosure;
    }
}

#[derive(Default)]
pub(super) struct Sheet {
    pub concert: bool,
    pub(super) hide_empty_staves: bool,
    faces: BTreeMap<String, Face>,
    aliases: BTreeMap<String, String>,
}

fn role(n: Xml<'_, '_>) -> &'static str {
    match n.tag_name().name() {
        "Jump" => "repeatRight",
        "Marker" if value(n, "style") == Some("repeat_right") => "repeatRight",
        "Marker" => "repeatLeft",
        "Volta" => "volta",
        "Tempo" => "tempo",
        "GradualTempoChange" => "tempoChange",
        "RehearsalMark" => "rehearsalMark",
        "Sticking" => "sticking",
        "StaffText" | "PlayTechAnnotation" => "staffText",
        "Expression" => "expression",
        "SystemText" => "systemText",
        "Lyrics"
            if value(n, "no")
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|v| v % 2 == 1) =>
        {
            "lyricsEven"
        }
        "Lyrics" => "lyricsOdd",
        "Dynamic" => "dynamics",
        "HairPin" => "hairpin",
        "TextLine"
            if value(n, "systemFlag") == Some("1")
                || n.parent_element()
                    .is_some_and(|p| value(p, "systemFlag") == Some("1")) =>
        {
            "systemTextLine"
        }
        "TextLine" => "textLine",
        "Pedal" => "pedal",
        "Ottava" => "ottava",
        "Fingering" => "fingering",
        "FiguredBass" => "figuredBass",
        "Harmony" => "chordSymbolA",
        "Glissando" => "glissando",
        "InstrumentChange" => "instrumentChange",
        "longName" => "longInstrument",
        "shortName" => "shortInstrument",
        "Tuplet" => "tuplet",
        "Text" => "frame",
        _ => "default",
    }
}

fn style_name(name: &str) -> String {
    match name {
        "subtitle" => "subTitle",
        "poet" => "lyricist",
        "system" => "systemText",
        "staff" => "staffText",
        "staff_text" => "staffText",
        "system_text" => "systemText",
        "system_text_line" => "systemTextLine",
        "text_line" => "textLine",
        "tempo_change" => "tempoChange",
        "chord_symbol_a" => "chordSymbolA",
        "chord_symbol_b" => "chordSymbolB",
        "figured_bass" => "figuredBass",
        "lyrics_odd" => "lyricsOdd",
        "lyrics_even" => "lyricsEven",
        "lyrics" => "lyricsOdd",
        "instrument_excerpt" => "partInstrument",
        "rehearsal_mark" => "rehearsalMark",
        "instrument_change" => "instrumentChange",
        "repeat_right" => "repeatRight",
        "repeat_left" => "repeatLeft",
        "guitar_fingering_lh" => "lhGuitarFingering",
        "guitar_fingering_rh" => "rhGuitarFingering",
        other => return other.replace('_', ""),
    }
    .into()
}

impl Sheet {
    pub fn load(data: Option<&[u8]>, score: Xml<'_, '_>) -> Result<Self> {
        let mut sheet = Self::default();
        // Bare MSCX and sparse sheets. These are the non-medium or
        // emphasized roles in a new score saved with MuseScore 4.6.
        for (role, pt, flags) in [
            ("title", 22., 0),
            ("subTitle", 14., 0),
            ("partInstrument", 14., 0),
            ("tempo", 12., 1),
            ("tempoChange", 12., 1),
            ("metronome", 12., 0),
            ("rehearsalMark", 14., 1),
            ("expression", 10., 2),
            ("hairpin", 10., 2),
            ("dynamics", 10., 2),
            ("fingering", 8., 0),
            ("figuredBass", 8., 0),
            ("tuplet", 9., 2),
            ("glissando", 8., 2),
        ] {
            sheet.faces.insert(
                role.into(),
                Face {
                    points: Some(pt),
                    flags,
                    flags_set: true,
                    ..Face::default()
                },
            );
        }
        for role in ["expression", "dynamics", "hairpin", "pedal", "sticking"] {
            sheet.faces.entry(role.to_owned()).or_default().side = Some(Placement::Below);
        }
        for role in [
            "textLine",
            "systemTextLine",
            "tempo",
            "tempoChange",
            "staffText",
            "systemText",
            "rehearsalMark",
        ] {
            sheet.faces.entry(role.to_owned()).or_default().side = Some(Placement::Above);
        }
        if let Some(mark) = sheet.faces.get_mut("rehearsalMark") {
            mark.enclosure = Some("rectangle".into());
            mark.frame_set = true;
        }
        if let Some(bytes) = data {
            sheet.archive(bytes).map_err(|mut err| {
                for diag in &mut err.diagnostics {
                    diag.origin = mujson_core::DiagnosticOrigin::MuseScore {
                        member: Some("score_style.mss".into()),
                    };
                }
                err
            })?;
        }
        for setting in elements(score) {
            match setting.tag_name().name() {
                "Style" => sheet.apply(setting),
                "concertPitch" => sheet.concert = setting.text().is_some_and(|s| s.trim() == "1"),
                _ => (),
            }
        }
        Ok(sheet)
    }

    fn archive(&mut self, data: &[u8]) -> Result<()> {
        let text = std::str::from_utf8(data)
            .map_err(|e| crate::xml::failure(INVALID, None, e.to_string()))?;
        let (doc, _) = crate::xml::parse(text)?;
        let root = doc.root_element();
        let style = if root.has_tag_name("Style") {
            root
        } else {
            child(root, "Style").ok_or_else(|| at(root, INVALID, "Check the score style sheet"))?
        };
        self.apply(style);
        Ok(())
    }

    fn apply(&mut self, style: Xml<'_, '_>) {
        for n in elements(style) {
            let name = n.tag_name().name();
            if name == "concertPitch" {
                self.concert = n.text().is_some_and(|s| s.trim() == "1");
                continue;
            }
            if name == "hideEmptyStaves" {
                self.hide_empty_staves = n.text() == Some("1");
            }
            if let Some(key) = name.strip_suffix("Name").filter(|k| k.starts_with("user")) {
                if let Some(label) = n.text() {
                    self.aliases.insert(label.to_owned(), key.to_owned());
                }
            }
            for tail in [
                "FontSize",
                "FontStyle",
                "Placement",
                "FrameType",
                "TextAlign",
                "Align",
                "Color",
            ] {
                if let Some(key) = name.strip_suffix(tail) {
                    self.faces.entry(key.to_string()).or_default().set(tail, n);
                    break;
                }
            }
        }
    }

    fn base(&self, n: Xml<'_, '_>, prefix: &str) -> Face {
        let mut face = self.faces.get(role(n)).cloned().unwrap_or_default();
        if let Some(name) = value(n, "style") {
            let key = style_name(name);
            if let Some(named) = self.faces.get(if self.faces.contains_key(&key) {
                &key
            } else {
                self.aliases.get(name).unwrap_or(&key)
            }) {
                face.overlay(named);
            }
        }
        for item in elements(n) {
            face.set(item.tag_name().name(), item);
        }
        for item in elements(n) {
            if let Some(tag) = item.tag_name().name().strip_prefix(prefix) {
                face.set(tag, item);
            }
        }
        face
    }

    pub fn kind_side(&self, n: Xml<'_, '_>) -> Option<Placement> {
        self.faces.get(role(n))?.side
    }
}
impl Sheet {
    pub fn face(&self, n: Xml<'_, '_>, runs: &BTreeMap<usize, Face>) -> Face {
        if let Some(face) = runs.get(&n.range().start) {
            return face.clone();
        }
        let mut face = self.base(n, "begin");
        if let Some(number) = child(n, "Number") {
            for item in elements(number) {
                face.set(item.tag_name().name(), item)
            }
        }
        face
    }
}
impl Reader<'_, '_> {
    pub(super) fn face(&self, node: Xml<'_, '_>) -> Face {
        self.input.sheet.face(node, &self.pending.text_faces)
    }
    fn read_text(&mut self, n: Xml<'_, '_>, run: Xml<'_, '_>) -> Result<(PrintedText, bool)> {
        let end = run.has_tag_name("endText");
        let mut face = self.input.sheet.base(n, if end { "end" } else { "begin" });
        let text = printed::read(run, &mut face)?;
        // The size of an isolated music glyph inside a word is not
        // evidence for the size of its letters.
        if face.first_points.is_some() {
            face.points = face.first_points
        }
        let (ink, flags) = common(&text);
        face.flags = flags;
        // The line may have a separate label at the far end. Those words
        // get a direction of their own at the final cut.
        let varied = face.mixed;
        self.pending
            .text_faces
            .insert(if end { run } else { n }.range().start, face);
        Ok((ink, varied))
    }

    // The dynamic typeface belongs to accompanying words, not to the
    // standard single music sign. Its enclosure and colour still apply.
    pub fn music_sign(&mut self, sign: Xml<'_, '_>) {
        let mut face = self.face(sign);
        face.points = None;
        face.flags = 0;
        self.pending.text_faces.insert(sign.range().start, face);
    }

    pub fn appearance(&self, n: Xml<'_, '_>, id: &str) -> Option<DirectionStyle> {
        let host = if n.has_tag_name("endText") {
            n.parent_element()?
        } else {
            n
        };

        let face = self.face(n);
        let style = DirectionStyle {
            of: id.into(),
            font: face.font(),
            color: face.color,
            enclosure: face.enclosure,
            alignment: face.alignment.filter(|s| {
                s != "left" && !matches!(host.tag_name().name(), "Dynamic" | "FiguredBass")
            }),
            ..DirectionStyle::default()
        };
        (style.placement.is_some()
            || style.font.is_some()
            || style.color.is_some()
            || style.enclosure.is_some()
            || style.alignment.is_some())
        .then_some(style)
    }
}

impl Reader<'_, '_> {
    pub(super) fn inscription_text(
        &mut self,
        host: Xml<'_, '_>,
        run: Xml<'_, '_>,
    ) -> Result<PrintedText> {
        let (ink, varied) = self.read_text(host, run)?;
        if varied {
            self.warn(
                host,
                MUSESCORE_PRINT_LOSS,
                "Kept the size of the first words. This inscription changes size in the middle",
            );
        }
        Ok(ink)
    }
}

pub(super) fn emphasis(flags: u8) -> Emphasis {
    match flags & 3 {
        1 => Emphasis::Bold,
        2 => Emphasis::Italic,
        3 => Emphasis::BoldItalic,
        _ => Emphasis::Plain,
    }
}

fn bits(e: Emphasis) -> u8 {
    match e {
        Emphasis::Bold => 1,
        Emphasis::Italic => 2,
        Emphasis::BoldItalic => 3,
        Emphasis::Plain => 0,
    }
}

// Emphasis common to the visible letters goes on the object. A space
// between words or a music glyph cannot cancel the emphasis of the words.
fn common(text: &PrintedText) -> (PrintedText, u8) {
    let flags = text
        .runs()
        .iter()
        .filter_map(|r| match r {
            PrintRun::Text { text, emphasis } if !text.trim().is_empty() => Some(bits(*emphasis)),
            _ => None,
        })
        .reduce(|a, b| a & b)
        .unwrap_or(0);
    let mut ink = PrintedText::default();
    for r in text.runs() {
        if let PrintRun::Text { text, emphasis: e } = r {
            ink.push_text(text, emphasis(bits(*e) & !flags))
        } else {
            ink.push_run(r)
        }
    }
    (ink.tidy(), flags)
}
