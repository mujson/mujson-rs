//! Both visits to a voice walk the same written timeline. A move changes
//! the cursor, never the end of the last occupied interval.
use super::rhythm::{grace, written};
use super::*;
use crate::xml::{add, div, mul, sub};
use mujson_core::written_value_duration;

pub(super) struct Cursor {
    /// Position of the next event, including moves in the source.
    pub beat: Rational,
    /// End of the last written item, before any unfilled gap.
    edge: Rational,
    pub at: Rational,
    ratio: Rational,
    pub stretch: Rational,
    length: Rational,
    tremolo: bool,
    order: i32,
    groups: Vec<Group>,
    attacks: usize,
}

struct Group {
    first_attack: usize,
    start: Rational,
    leading: Rational,
    ratio: Rational,
    normal: i32,
    base: Option<Rational>,
}

pub(super) struct Step {
    pub gap: Option<Rational>,
    pub kind: Kind,
}
pub(super) enum Kind {
    Sign,
    Open {
        actual: i32,
        normal: i32,
        level: u32,
    },
    Close {
        pad: Option<Rational>,
        prefix: bool,
        length: Rational,
    },
    Skip,
    Grace {
        name: &'static str,
        slash: bool,
        after: bool,
        index: i32,
    },
    ShortRest(Rational),
    Timed(Duration),
}

pub(super) struct Duration {
    pub kind: WrittenValue,
    pub dots: Option<u8>,
    pub duration: Rational,
    pub scale: Rational,
    pub paired: bool,
    pub tuplets: Option<Tuplets>,
}

// An attack can open an inner group while continuing an outer one.
#[derive(Clone, Copy)]
pub(super) struct Tuplets {
    pub first: bool,
    pub continuing: bool,
}
impl Cursor {
    pub fn new(stretch: Rational, length: Rational) -> Self {
        Self {
            stretch,
            length,
            beat: Rational::ZERO,
            edge: Rational::ZERO,
            at: Rational::ZERO,
            ratio: Rational::ONE,
            tremolo: false,
            order: 0,
            groups: vec![],
            attacks: 0,
        }
    }
    pub fn step(&mut self, node: Xml<'_, '_>) -> Result<Step> {
        self.at = self.beat;
        let mut gap = None;
        let kind = match node.tag_name().name() {
            "location" => {
                self.move_by(node)?;
                Kind::Sign
            }
            "TimeSig" => {
                self.stretch = context::signature(node)?.1;
                Kind::Sign
            }
            "Tuplet" => {
                let leading = sub(node, self.beat, self.edge)?;
                gap = self.gap(node)?;
                self.open(node, leading)?
            }
            "endTuplet" => {
                if self.beat > self.edge {
                    gap = self.gap(node)?;
                }
                self.close(node)?
            }
            "Chord" | "Rest" => self.attack(node, &mut gap)?,
            _ => Kind::Sign,
        };
        Ok(Step { gap, kind })
    }

    pub fn finish(&self) -> Result<()> {
        if !self.groups.is_empty() {
            return Err(xml::failure(
                INVALID,
                None,
                "A tuplet has no end in this voice",
            ));
        }
        Ok(())
    }
    fn move_by(&mut self, node: Xml<'_, '_>) -> Result<()> {
        for offset in elements(node) {
            if !matches!(offset.tag_name().name(), "fractions" | "timeTick")
                && offset
                    .text()
                    .is_none_or(|t| t.trim().parse::<i32>() != Ok(0))
            {
                return Err(at(
                    offset,
                    UNSUP,
                    "This move between events goes beyond the current voice or measure",
                ));
            }
        }
        let shift = context::whole(node, value(node, "fractions").unwrap_or("0"))?;
        self.beat = add(node, self.beat, shift)?;

        Ok(())
    }
    fn gap(&mut self, node: Xml<'_, '_>) -> Result<Option<Rational>> {
        let scale = mul(node, self.ratio, self.stretch)?;
        let delta = sub(node, self.beat, self.edge)?;
        if delta < Rational::ZERO {
            return Err(at(node, UNSUP, "Two events overlap"));
        }

        self.edge = self.beat;
        (delta > Rational::ZERO)
            .then(|| div(node, delta, scale))
            .transpose()
    }
    fn open(&mut self, node: Xml<'_, '_>, leading: Rational) -> Result<Kind> {
        let depth = self.groups.len();
        if depth >= 16 {
            return Err(at(node, UNSUP, "This tuplet is nested too deeply"));
        }
        let a = integer(node, "actualNotes")?;
        let b = integer(node, "normalNotes")?;
        if a <= 0 || b <= 0 {
            return Err(at(node, INVALID, "Use positive numbers in this tuplet"));
        }

        let ratio = Rational::new(b.into(), a as u32).map_err(|why| at(node, INVALID, why))?;

        self.groups.push(Group {
            first_attack: self.attacks,
            start: self.beat,
            leading,
            ratio: self.ratio,
            normal: b,
            base: value(node, "baseNote")
                .and_then(common::durations::written_type)
                .and_then(|kind| written_value_duration(kind, 0)),
        });
        self.ratio = mul(node, self.ratio, ratio)?;
        Ok(Kind::Open {
            actual: a,
            normal: b,
            level: depth as u32 + 1,
        })
    }

    // Sparse tuplets can omit their initial rest. When the exact deficit
    // equals the move before the group, that move belongs inside it.
    // Padding changes the written edge, not the next location's origin.
    fn close(&mut self, node: Xml<'_, '_>) -> Result<Kind> {
        let g = self
            .groups
            .pop()
            .ok_or_else(|| at(node, INVALID, "A tuplet ends without a beginning"))?;
        let scale = mul(node, g.ratio, self.stretch)?;
        let mut pad = None;
        let mut prefix = false;
        if let Some(base) = g.base {
            let extent = mul(
                node,
                base,
                mul(node, scale, Rational::new(g.normal.into(), 1).unwrap())?,
            )?;
            let limit = add(node, g.start, extent)?;
            if self.edge < limit && self.beat == self.edge {
                let left = sub(node, limit, self.edge)?;
                pad = Some(div(node, left, mul(node, self.ratio, self.stretch)?)?);
                prefix = g.leading == left;
                if !prefix {
                    self.edge = limit;
                }
            }
        }
        self.ratio = g.ratio;
        // Moving the prefix inside also moves the start of an all-space group.
        let start = if prefix {
            sub(node, g.start, g.leading)?
        } else {
            g.start
        };
        Ok(Kind::Close {
            pad,
            prefix,
            length: div(node, sub(node, self.edge, start)?, scale)?,
        })
    }
    fn attack(&mut self, node: Xml<'_, '_>, gap: &mut Option<Rational>) -> Result<Kind> {
        if let Some((name, slash, after)) = grace(node) {
            let index = self.order;
            self.order += 1;
            return Ok(Kind::Grace {
                name,
                slash,
                after,
                index,
            });
        }
        self.order = 0;
        let (kind, mut dots) = written(node)?;
        let first = child(node, "TremoloTwoChord").is_some();
        let paired = first || self.tremolo;
        self.tremolo = first;
        let scale = mul(node, self.ratio, self.stretch)?;
        let rest = node.has_tag_name("Rest");
        if rest && hidden(node) && kind != WrittenValue::Measure {
            let duration = match value(node, "duration") {
                Some(raw) => context::whole(node, raw)?,
                None => written_value_duration(kind.as_str(), dots.unwrap_or(0))
                    .ok_or_else(|| at(node, INVALID, "Check this rest"))?,
            };
            self.beat = add(node, self.beat, mul(node, duration, scale)?)?;

            return Ok(Kind::Skip);
        }
        *gap = self.gap(node)?;
        if kind != WrittenValue::Measure && !paired {
            if let Some(raw) = value(node, "duration") {
                let exact = context::whole(node, raw)?;
                if written_value_duration(kind.as_str(), dots.unwrap_or(0)) != Some(exact) {
                    if !node.has_tag_name("Rest") {
                        return Err(at(
                            node,
                            UNSUP,
                            "The actual duration disagrees with the written note value",
                        ));
                    }

                    self.beat = add(node, self.beat, mul(node, exact, scale)?)?;
                    self.edge = self.beat;
                    return Ok(Kind::ShortRest(exact));
                }
            }
        } else if kind == WrittenValue::Measure {
            dots = None;
        }
        let mut duration = if kind == WrittenValue::Measure {
            self.length
        } else {
            let written = written_value_duration(kind.as_str(), dots.unwrap_or(0))
                .ok_or_else(|| at(node, INVALID, "Check this note value"))?;
            mul(node, written, scale)?
        };
        if paired {
            duration = div(node, duration, Rational::new(2, 1).unwrap())?;
        }

        self.beat = add(node, self.beat, duration)?;
        self.edge = self.beat;
        let tuplets = self.groups.last().map(|inner| Tuplets {
            first: inner.first_attack == self.attacks,
            continuing: self.groups[0].first_attack < self.attacks,
        });
        self.attacks += 1;
        Ok(Kind::Timed(Duration {
            tuplets,
            kind,
            dots,
            duration,
            scale,
            paired,
        }))
    }
}
