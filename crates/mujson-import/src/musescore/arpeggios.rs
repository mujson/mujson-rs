use super::*;
pub(super) struct Roll<'a, 'i> {
    pub(super) sign: Xml<'a, 'i>,
    pub(super) staff: usize,
    pub(super) voice: usize,
    pub(super) bar: usize,
    pub(super) beat: Rational,
    pub(super) bottom: String,
    pub(super) top: String,
}

impl Reader<'_, '_> {
    pub(super) fn finish_rolls(&mut self) -> Result<()> {
        let mut covered = BTreeSet::new();
        // A shared cross-staff stroke can also be saved on each constituent
        // chord. Resolve the enclosing stroke first, before its local copies.
        let mut rolls = std::mem::take(&mut self.pending.arps);
        rolls.sort_by_key(|r| (r.bar, r.beat, r.staff, r.voice));
        for roll in rolls {
            let sign = roll.sign;
            let mode = value(sign, "subtype").unwrap_or("0");
            let mut bottom = roll.bottom;
            let top = roll.top;
            let count = number::<usize>(sign, "span", INVALID)?.unwrap_or(1);
            // The interval counts tracks, including silent voices.
            let extra = roll
                .voice
                .checked_add(count.saturating_sub(1))
                .ok_or_else(|| at(sign, INVALID, "Check the arpeggio span"))?
                / 4;
            let end = roll
                .staff
                .checked_add(extra)
                .filter(|&j| {
                    j < self.input.staffs.len()
                        && self.input.staffs[j].first == self.input.staffs[roll.staff].first
                })
                .ok_or_else(|| at(sign, UNSUP, "The arpeggio reaches outside this part"))?;
            if covered.contains(&(roll.bar, roll.beat, roll.staff, mode == "3")) {
                self.warn(
                    sign,
                    SOURCE_REPAIRED,
                    "Kept one copy of the arpeggio across these staves",
                );
                continue;
            }
            if end > roll.staff {
                let lower = (roll.staff + 1..=end)
                    .rev()
                    .find_map(|s| self.pending.columns.get(&(s, roll.bar, roll.beat)));
                if let Some((_, key)) = lower.and_then(|rows| rows.iter().min()) {
                    bottom = key.clone();
                    for j in roll.staff + 1..=end {
                        covered.insert((roll.bar, roll.beat, j, mode == "3"));
                    }
                }
            }
            if mode == "3" {
                if bottom == top {
                    return Err(at(
                        sign,
                        UNSUP,
                        "A non-arpeggio bracket needs a bottom and a top note",
                    ));
                }
                let index = self.out.signs.non_arpeggiate.as_ref().map_or(0, Vec::len);
                self.out
                    .origins
                    .record(format!("/music/spans/non_arpeggiate/{index}"), None, sign);
                push(
                    &mut self.out.signs.non_arpeggiate,
                    NonArpeggiate {
                        id: None,
                        bottom,
                        top,
                    },
                );
            } else {
                let mut row = Arpeggio::new(bottom, top);
                row.direction = match mode {
                    "0" => None,
                    "1" | "4" => Some("up".into()),
                    "2" | "5" => Some("down".into()),
                    _ => return Err(at(sign, UNSUP, "Check this arpeggio arrow")),
                };
                push(&mut self.out.signs.arpeggio, row);
            }
        }
        Ok(())
    }
}
