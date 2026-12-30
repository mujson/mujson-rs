//! What printed sounds can account for a hidden head. Times of all heads of an
//! arpeggio are those of the chord; a rolled chord supplies only its own pitches.
//! Readers supply one part and measure at a time. N is an opaque source handle.
use crate::HiddenNotes;
use mujson_core::schema::{NotationSize, NoteheadShape, WrittenValue};
use mujson_core::Rational;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Sound<'a> {
    Pitch(i32),
    Kit(usize, (Option<usize>, i32)),
    Instrument(&'a str),
    Drum(Option<&'a str>, Option<&'a str>, &'a str),
}

pub(crate) struct Event<'a, N, V> {
    pub note: N,
    pub sound: Sound<'a>,
    pub start: Rational,
    pub end: Rational,
    pub grace: bool,
    pub voice: V,
    pub printed: bool,
    /// Display staff and written spelling. Unpitched events cannot share a pitched head.
    pub head: Option<(usize, String)>,
    pub printed_stem: bool,
    pub tie_start: bool,
    pub tie_stop: bool,
    pub ornament: bool,
    pub playback: bool,
    pub tremolo: Option<(Rational, Rational)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Silent,
    Copy,
    Refuse,
    Drop,
    Show,
}
/// For each sound, store only starts that extend the farthest covered end.
/// Looking up the last such start before a note also handles overlapping voices.
#[derive(Default)]
struct Covers<'a>(BTreeMap<Sound<'a>, Vec<(Rational, Rational)>>);

impl<'a> Covers<'a> {
    fn insert(&mut self, sound: Sound<'a>, start: Rational, end: Rational) {
        let spans = self.0.entry(sound).or_default();
        if spans.last().is_none_or(|(_, last)| end > *last) {
            spans.push((start, end));
        }
    }

    fn contains(&self, sound: Sound<'a>, start: Rational, end: Rational) -> bool {
        self.0.get(&sound).is_some_and(|spans| {
            let i = spans.partition_point(|(at, _)| *at <= start);
            i > 0 && spans[i - 1].1 >= end
        })
    }
}

#[derive(Default)]
pub(crate) struct Review<'a> {
    pub pairs: Vec<(usize, usize)>,
    played: Covers<'a>,
    ornaments: Covers<'a>,
    tremolos: Covers<'a>,
    grace: std::collections::BTreeSet<(Rational, Sound<'a>)>,
    pub printed: BTreeMap<(Rational, bool, Sound<'a>), Option<usize>>,
}

impl<'a> Review<'a> {
    // MuJSON plays the printed music even if the source muted it to play
    // an ornament in a hidden voice. Only the hidden note's own playback
    // flag can make it Silent. Ties and tremolos follow the same ink.
    fn index<N, V>(&mut self, rows: &[Event<'a, N, V>]) {
        let mut tremolos = Vec::new();
        for (i, row) in rows.iter().enumerate().filter(|(_, r)| r.printed) {
            self.printed
                .entry((row.start, row.grace, row.sound))
                .and_modify(|p| *p = None)
                .or_insert(Some(i));
            if row.grace {
                self.grace.insert((row.start, row.sound));
                continue;
            }
            self.played.insert(row.sound, row.start, row.end);
            if row.ornament {
                self.ornaments.insert(row.sound, row.start, row.end);
            }
            if let Some((lo, hi)) = row.tremolo {
                tremolos.push((lo, hi, row.sound));
            }
        }
        // A second tremolo head also covers attacks before its written start.
        tremolos.sort_unstable();
        for (lo, hi, sound) in tremolos {
            self.tremolos.insert(sound, lo, hi);
        }
    }

    fn covers<N, V>(&self, row: &Event<'a, N, V>) -> bool {
        if row.grace {
            return self.grace.contains(&(row.start, row.sound));
        }
        if self.played.contains(row.sound, row.start, row.end)
            || self.tremolos.contains(row.sound, row.start, row.end)
        {
            return true;
        }
        let Sound::Pitch(pitch) = row.sound else {
            return false;
        };
        (pitch.saturating_sub(4)..=pitch.saturating_add(4))
            .any(|p| self.ornaments.contains(Sound::Pitch(p), row.start, row.end))
    }

    pub fn decide<N, V>(&self, row: &Event<'a, N, V>, mode: HiddenNotes) -> Action {
        if !row.playback {
            return Action::Silent;
        }
        if self.covers(row) {
            return Action::Copy;
        }
        match mode {
            HiddenNotes::Refuse => Action::Refuse,
            HiddenNotes::Drop => Action::Drop,
            HiddenNotes::Show => Action::Show,
        }
    }
}

/// Return the hidden and printed indices in the sorted slice. Both readers
/// need the original printed partner even when the partner follows the note.
pub(crate) fn prepare<'a, N: Copy, V: Ord + Copy>(
    rows: &mut [Event<'a, N, V>],
    link: impl FnMut(N) -> Vec<(String, bool)>,
) -> Review<'a> {
    rows.sort_by_key(|row| row.start);
    let pairs = share_heads(rows);
    pair_tremolos(rows, link);
    extend_ties(rows);
    let mut review = Review {
        pairs,
        ..Review::default()
    };
    review.index(rows);
    review
}

/// One printed head can serve two measured voices of the same part.
/// Match the staff on the page, including cross-staff chords. Only ink
/// in the original can be a partner. Duration and playback are independent.
fn share_heads<N, V: PartialEq>(rows: &mut [Event<'_, N, V>]) -> Vec<(usize, usize)> {
    // At most two distinct source voices are needed to answer any query:
    // if the first is our own, the second is necessarily another voice.
    let mut partners = BTreeMap::new();
    for (i, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.printed && !r.grace)
    {
        if let Some(head) = &row.head {
            let (first, second) = partners.entry((row.start, head)).or_insert((i, None));
            if rows[*first].voice != row.voice {
                second.get_or_insert(i);
            }
        }
    }
    let mut shared = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if row.grace || row.printed || !row.printed_stem {
            continue;
        }
        let Some(head) = &row.head else { continue };
        if let Some(&(first, second)) = partners.get(&(row.start, head)) {
            if rows[first].voice != row.voice {
                shared.push((i, first))
            } else if let Some(j) = second {
                shared.push((i, j))
            }
        }
    }
    for &(i, _) in &shared {
        rows[i].printed = true;
    }
    shared
}

/// Only the ink of the shared head comes from the printed voice. Keep the
/// hidden voice's written value, stem, dots and other signs. Compare effective
/// values first: even an unmarked half note can require an override on an eighth.
#[derive(Default)]
pub(crate) struct HeadLook {
    pub shape: Option<NoteheadShape>,
    pub filled: Option<bool>,
    pub size: Option<NotationSize>,
    pub smufl: Option<String>,
    pub color: Option<String>,
    pub bracketed: Option<String>,
}

impl HeadLook {
    pub fn share(&mut self, kind: WrittenValue, printed: Self, printed_kind: WrittenValue) {
        use mujson_core::interop::notehead_filled;
        let fill = printed
            .filled
            .unwrap_or_else(|| notehead_filled(printed_kind));
        self.filled = (fill != notehead_filled(kind)).then_some(fill);
        self.shape = printed.shape.filter(|s| *s != NoteheadShape::Normal);
        let size = printed.size.unwrap_or(NotationSize::Full);
        self.size = (self.size.unwrap_or(NotationSize::Full) != size).then_some(size);
        let shape = self.shape.unwrap_or(NoteheadShape::Normal);
        self.smufl = printed.smufl.filter(|name| {
            mujson_core::interop::notehead_glyph(kind, shape, fill) != Some(name.as_str())
        });
        // The core requires the same ink and brackets on both references.
        self.bracketed = printed.bracketed;
        self.color = printed.color.filter(|ink| self.color.as_ref() != Some(ink));
    }
}

/// Either printed pitch can sound throughout a two-note tremolo.
/// Keep the note times for ties, ornaments and placing signs.
fn pair_tremolos<N: Copy, V: Ord + Copy>(
    rows: &mut [Event<'_, N, V>],
    mut link: impl FnMut(N) -> Vec<(String, bool)>,
) {
    let mut starts = BTreeMap::new();
    for index in 0..rows.len() {
        let row = &rows[index];
        let (note, voice, printed, grace) = (row.note, row.voice, row.printed, row.grace);
        if !printed || grace {
            continue;
        }
        for (number, is_start) in link(note) {
            let key = (voice, number);
            if is_start {
                starts.insert(key, index);
            } else if let Some(first) = starts.remove(&key) {
                let span = Some((rows[first].start, rows[index].end));
                rows[first].tremolo = span;
                rows[index].tremolo = span;
            }
        }
    }
}

/// A printed tie can account for several shorter playback notes.
fn extend_ties<N, V: Ord + Copy>(rows: &mut [Event<'_, N, V>]) {
    let mut stops = BTreeMap::new();
    for row in rows
        .iter_mut()
        .filter(|event| event.printed && !event.grace)
        .rev()
    {
        if row.tie_start {
            if let Some(&end) = stops.get(&(row.voice, row.sound, row.end)) {
                row.end = end;
            }
        }
        if row.tie_stop {
            stops.insert((row.voice, row.sound, row.start), row.end);
        }
    }
}
