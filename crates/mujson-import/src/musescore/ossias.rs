//! Attach independent, locally printed staves after checking the original
//! reading. A failed transfer must leave the entire source staff intact.
use super::*;
use mujson_core::{Read, Score};
use std::ops::Range;

mod identify;
mod signs;
type Losses = BTreeSet<Reason>;
mod passes;
mod transfer;
mod verses;

struct Passage {
    bars: Range<usize>,
    group: String,
    staff: String,
    voices: Vec<String>,
    clef: bool,
}

struct Plan {
    part: String,
    staff: String,
    host: String,
    host_staff: String,
    below: bool,
    small: bool,
    verse: Option<u32>,
    title: Option<String>,
    runs: Vec<Passage>,
}
type Reason = &'static str;

impl Plan {
    fn at(&self, m: usize) -> Option<&Passage> {
        self.runs.iter().find(|r| r.bars.contains(&m))
    }
    fn convert(&self, score: &Score, losses: &mut Losses) -> std::result::Result<Read, Reason> {
        let mut doc = score.document().clone();
        self.transfer(&mut doc, score, losses)?;
        let checked = mujson_core::check_with_notices(doc).map_err(|why| {
            match why.diagnostics.first().map(|d| d.code) {
                Some("INCOMPLETE_CHOICE_WORD") => {
                    "a lyric word would be split by a change of reading"
                }
                Some("INVALID_OSSIA_TARGET" | "INVALID_OSSIA_RANGE") => {
                    "a printed item or a connection crosses the passage edge"
                }
                _ => "the notation of this passage cannot be preserved on an ossia staff",
            }
        })?;
        Ok(checked)
    }
}

impl Reader<'_, '_> {
    pub(super) fn ossias(&mut self, mut read: Read, source: Xml<'_, '_>) -> Read {
        let tracks: Vec<_> = children(source, "Part")
            .flat_map(|p| children(p, "Staff"))
            .collect();
        for (index, plan) in self.plans(source, &read.score, &tracks) {
            let mut losses = Losses::new();
            let reason = match plan.and_then(|plan| {
                let score = plan.convert(&read.score, &mut losses)?;
                let host = self
                    .input
                    .staffs
                    .iter()
                    .position(|s| s.id == plan.host_staff)
                    .expect("a host staff");
                let ranges = plan
                    .runs
                    .iter()
                    .map(|pass| {
                        let first = pass.bars.start + 1;
                        let last = pass.bars.end;
                        if first == last {
                            format!("measure {first}")
                        } else {
                            format!("measures {first}–{last}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                self.out.notices.push(xml::notice(
                    tracks[index],
                    MUSESCORE_OSSIA_READ,
                    format!(
                        "Read staff {} as an ossia of staff {} in {ranges}",
                        index + 1,
                        host + 1
                    ),
                ));
                Ok(score)
            }) {
                Ok(result) => {
                    for loss in losses {
                        self.warn(
                            tracks[index],
                            MUSESCORE_PRINT_LOSS,
                            format!("On extra staff {}: {loss}", index + 1),
                        );
                    }
                    read = result;
                    continue;
                }
                Err(why) => why,
            };
            self.warn(
                tracks[index],
                MUSESCORE_PRINT_LOSS,
                format!(
                    "Kept the extra staff {} as an ordinary staff because {reason}",
                    index + 1
                ),
            );
        }
        read
    }
}
