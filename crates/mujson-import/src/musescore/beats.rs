//! A position is in 32nds from the written bar start. The three
//! hexadecimal digits (low first) govern eighths, 16ths, and 32nds.
//! A cut at a finer level than the current one cannot remove its primary.
use super::*;

#[derive(Default)]
pub(super) struct Cuts {
    nodes: BTreeMap<u32, u32>,
    ordered: bool,
}

// Nodes are local to the bar. The duration grid used at a quarter
// boundary is absolute. With a 1/16 pickup an eighth at that boundary
// can also trigger a 16th cut, until a complementary bar realigns it.
pub(super) fn phase(origin: Rational) -> u32 {
    for flags in 1..=3 {
        if origin
            .checked_mul(Rational::new(1 << flags, 1).unwrap())
            .is_ok_and(|v| v.whole().is_some())
        {
            return flags;
        }
    }
    0
}

impl Cuts {
    pub(super) fn read(sig: Xml<'_, '_>) -> Option<Self> {
        let group = child(sig, "Groups")?;
        let mut result = Self {
            ordered: true,
            ..Self::default()
        };
        for n in children(group, "Node") {
            let (Some(pos), Some(action)) = (
                n.attribute("pos").and_then(|v| v.parse().ok()),
                n.attribute("action").and_then(|v| v.parse().ok()),
            ) else {
                result.ordered = false;
                continue;
            };
            if result
                .nodes
                .last_key_value()
                .is_some_and(|(last, _)| *last >= pos)
            {
                result.ordered = false;
            }
            result.nodes.insert(pos, action);
        }
        Some(result)
    }

    // A common cut starts a written beat. Selective cuts can only
    // be represented by individual beam edges.
    pub(super) fn grouping(&self, time: &str) -> Option<String> {
        if !self.ordered {
            return None;
        }
        let (a, b) = time.split_once('/')?;
        let count = a.parse::<u32>().ok()?;
        let unit = 32_u32.checked_div(b.parse().ok()?)?;
        let mut last = 0;
        let mut result = Vec::new();
        for (&pos, &bits) in &self.nodes {
            if bits != 0x111 || unit == 0 || pos % unit != 0 {
                return None;
            }
            let beat = pos / unit;
            if beat <= last || beat >= count {
                return None;
            }
            result.push((beat - last).to_string());
            last = beat;
        }
        if result.is_empty() {
            return None;
        }
        result.push((count - last).to_string());
        Some(format!("{}/{b}", result.join("+")))
    }
    pub(super) fn at(&self, moment: Rational, phase: u32) -> Onset {
        let slot = moment
            .checked_mul(Rational::new(8, 1).unwrap())
            .ok()
            .and_then(|r| r.whole())
            .and_then(|p| u32::try_from(p).ok());

        let action = slot
            .and_then(|p| self.nodes.get(&p))
            .copied()
            .unwrap_or_default();
        Onset {
            slot,
            action,
            phase,
        }
    }
}

// Facts at the attack, independent of its neighbours.
#[derive(Clone, Copy)]
pub(super) struct Onset {
    slot: Option<u32>,
    action: u32,
    phase: u32,
}
impl Onset {
    pub(super) fn quarter(self) -> bool {
        self.slot.is_some_and(|p| p % 8 == 0)
    }

    // At the quarter pick the shorter value on either side. An empty
    // nibble at that level falls back to the note actually at the cut.
    pub(super) fn depth(self, right: u32, shortest: u32) -> u32 {
        let levels = if self.quarter() {
            right.max(shortest).max(self.phase)
        } else {
            right
        };
        let digit = |n: u32| (self.action >> (4 * n.saturating_sub(1).min(2))) & 15;
        let mut action = digit(levels);
        if action == 0 && self.quarter() && levels != right {
            action = digit(right);
        }
        match action {
            1..=3 => action - 1,
            _ => right,
        }
    }
}
