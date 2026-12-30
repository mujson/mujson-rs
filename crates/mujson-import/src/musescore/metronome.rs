//! An equation must be in the ink. The separate playback rate can describe
//! an invisible tempo or disagree with the printed number.
use super::*;
use crate::common::words::{beat_value, rate};
use mujson_core::{PrintRun, PrintedText};

// Normalizing emphasis can put an isolated plain space between
// the music font and a bold equals sign.
fn skip_space(mut runs: &[PrintRun]) -> &[PrintRun] {
    while let Some((PrintRun::Text { text, .. }, tail)) = runs.split_first() {
        if !text.trim().is_empty() {
            break;
        }
        runs = tail;
    }
    runs
}

fn beat(runs: &[PrintRun]) -> Option<(String, &[PrintRun])> {
    let (PrintRun::Glyph(g), mut tail) = runs.split_first()? else {
        return None;
    };
    let mut unit = beat_value(g.name)?.to_owned();
    while let Some((PrintRun::Glyph(dot), rest)) = skip_space(tail).split_first() {
        if dot.name != "metAugmentationDot" {
            break;
        }
        if unit.ends_with("..") {
            return None;
        }
        unit.push('.');
        tail = rest;
    }
    Some((unit, tail))
}

fn equation<'a>(
    runs: &'a [PrintRun],
    mark: &mut Tempo,
    ink: &mut PrintedText,
) -> Option<&'a [PrintRun]> {
    let (unit, rest) = beat(runs)?;
    let (PrintRun::Text { text, emphasis }, tail) = skip_space(rest).split_first()? else {
        return None;
    };
    let rhs = text.trim_start().strip_prefix('=')?.trim_start();
    let (rhs, emphasis, tail) = if rhs.is_empty() {
        match skip_space(tail).split_first() {
            Some((PrintRun::Text { text, emphasis }, after)) => {
                (text.trim_start(), emphasis, after)
            }
            _ => (rhs, emphasis, tail),
        }
    } else {
        (rhs, emphasis, tail)
    };
    let rest = if rhs.is_empty() {
        let (other, after) = beat(skip_space(tail))?;
        mark.equals = Some(other);
        after
    } else {
        let digits = rhs.trim_start_matches(|c: char| c.is_ascii_digit());
        let raw = &rhs[..rhs.len() - digits.len()];
        if raw.is_empty()
            || digits.trim_start().starts_with(['–', '-', '~', '—', '/'])
            || digits
                .strip_prefix('.')
                .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))
        {
            return None;
        }
        let bpm = rate(raw).parse::<u32>().ok().filter(|v| *v > 0)?;
        mark.bpm = Some(bpm.into());
        ink.push_run(&PrintRun::Auto);
        ink.push_text(digits, *emphasis);
        tail
    };
    if mark.equals.is_some() {
        ink.push_run(&PrintRun::Auto);
    }
    mark.beat = (unit != "4").then_some(unit);
    Some(rest)
}

pub(super) fn read(text: &PrintedText, at: Rational) -> Option<Tempo> {
    let mut mark = Tempo {
        id: None,
        at: local(at),
        beat: None,
        bpm: None,
        equals: None,
        text: None,
        return_to: None,
        times: None,
        of: None,
    };
    let mut ink = PrintedText::default();
    let mut runs = text.runs();
    while let Some((run, tail)) = runs.split_first() {
        if let Some(after) = equation(runs, &mut mark, &mut ink) {
            for r in after {
                ink.push_run(r);
            }
            let ink = ink.tidy();
            mark.text = (!ink.is_auto()).then(|| ink.to_string());
            return Some(mark);
        }
        ink.push_run(run);
        runs = tail;
    }
    None
}
