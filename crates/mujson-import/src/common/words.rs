//! Meaning of printed instructions, independent of their source.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum TimingWords {
    Free,
    Follow,
    Return,
    Swing,
    Straight,
}

pub(crate) fn normalize(words: &str) -> String {
    words
        .to_lowercase()
        .trim_matches(|ch: char| ch.is_whitespace() || ".()[]:".contains(ch))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub(crate) fn timing(normalized: &str) -> Option<TimingWords> {
    Some(match normalized {
        "free time" | "freely" | "senza tempo" | "senza misura" | "senza rigore" | "a piacere"
        | "à volonté" | "sans rigueur" | "frei im takt" | "ad lib" | "ad libitum" | "recit"
        | "recitativo" | "récitatif" | "cadenza" | "cadence" | "tempo rubato" => TimingWords::Free,
        "colla voce" | "colla parte" | "col canto" | "col basso" | "suivez la voix"
        | "suivre le chant" | "mit der singstimme" => TimingWords::Follow,
        "a tempo" | "tempo" | "tempo i" | "tempo 1" | "tempo primo" | "1° tempo" | "1º tempo"
        | "au mouvement" | "premier mouvement" | "im takt" | "wieder im tempo" => {
            TimingWords::Return
        }
        other => {
            let style = [
                " 8ths",
                " 8th",
                " 8's",
                " eighths",
                " quavers",
                " 16ths",
                " 16th",
                " 16's",
                " sixteenths",
                " semiquavers",
            ]
            .into_iter()
            .find_map(|suffix| other.strip_suffix(suffix))
            .unwrap_or(other);
            match style {
                "swing" | "slow swing" | "medium swing" | "med. swing" | "fast swing"
                | "light swing" | "shuffle" | "slow shuffle" | "fast shuffle" => TimingWords::Swing,
                "straight" | "play straight" | "even" | "binaire" | "end swing" | "no swing" => {
                    TimingWords::Straight
                }
                _ => return None,
            }
        }
    })
}
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Navigation {
    Segno,
    Coda,
    DaCapo,
    DalSegno,
    Fine,
    ToCoda,
}

pub(crate) fn inscription_rule(raw: &str) -> Option<Navigation> {
    let normalized = raw.trim().trim_end_matches('.').to_lowercase();
    let joined = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters = joined.replace(['.', ' '], "");
    if letters == "fine" {
        Some(Navigation::Fine)
    } else if joined.starts_with("da capo")
        || joined.ends_with("da capo")
        || letters == "dc"
        || matches!(letters.as_str(), "dcalfine" | "dcalcoda")
    {
        Some(Navigation::DaCapo)
    } else if joined.starts_with("dal segno")
        || matches!(letters.as_str(), "ds" | "dsalfine" | "dsalcoda")
    {
        Some(Navigation::DalSegno)
    } else if joined.starts_with("to coda") {
        Some(Navigation::ToCoda)
    } else {
        None
    }
}
const BEATS: &[(&str, &str)] = &[
    ("breve", "metNoteDoubleWhole"),
    ("1", "metNoteWhole"),
    ("2", "metNoteHalfUp"),
    ("4", "metNoteQuarterUp"),
    ("8", "metNote8thUp"),
    ("16", "metNote16thUp"),
    ("32", "metNote32ndUp"),
    ("64", "metNote64thUp"),
    ("128", "metNote128thUp"),
    ("256", "metNote256thUp"),
    ("512", "metNote512thUp"),
    ("1024", "metNote1024thUp"),
];
pub(crate) fn beat_glyph(value: &str) -> Option<&'static str> {
    BEATS
        .iter()
        .find_map(|&(beat, glyph)| (beat == value).then_some(glyph))
}
pub(crate) fn beat_value(name: &str) -> Option<&'static str> {
    BEATS
        .iter()
        .find_map(|&(beat, glyph)| (glyph == name).then_some(beat))
}
pub(crate) fn rate(raw: &str) -> &str {
    if raw.bytes().all(|byte| byte.is_ascii_digit()) {
        raw.trim_start_matches('0')
    } else {
        raw
    }
}

pub(crate) fn soft_pedal(raw: &str) -> bool {
    matches!(
        raw.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .trim_end_matches('.'),
        "una corda" | "u.c" | "u. c" | "tre corde"
    )
}

pub(crate) const SIZES: [(&str, f64); 7] = [
    ("xx_small", 0.6),
    ("x_small", 0.75),
    ("small", 8.0 / 9.0),
    ("medium", 1.0),
    ("large", 1.2),
    ("x_large", 1.5),
    ("xx_large", 2.0),
];

pub(crate) fn relative_size(relative: f64) -> String {
    let (name, _) = SIZES
        .iter()
        .min_by(|(_, first), (_, second)| {
            (relative - first)
                .abs()
                .total_cmp(&(relative - second).abs())
        })
        .expect("all seven CSS sizes");
    (*name).into()
}

pub(crate) fn timing_description(class: TimingWords) -> &'static str {
    match class {
        TimingWords::Free => "free timing",
        TimingWords::Follow => "an instruction to follow another part",
        TimingWords::Return => "a return to tempo",
        TimingWords::Swing => "swing",
        TimingWords::Straight => "straight rhythm",
    }
}
