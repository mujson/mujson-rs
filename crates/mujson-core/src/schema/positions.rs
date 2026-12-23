use super::*;

impl Document {
    /// Find a global cut field recorded during wire validation.
    pub(crate) fn global_position_mut(&mut self, pointer: &str) -> Option<&mut String> {
        fn index(text: &str) -> Option<usize> {
            text.parse().ok()
        }
        let path: Vec<_> = pointer.strip_prefix('/')?.split('/').collect();
        macro_rules! field {
            ($table:expr, $row:expr, $field:ident) => {
                Some(&mut $table.as_mut()?.get_mut(index($row)?)?.$field)
            };
        }
        macro_rules! endpoint {
            ($table:expr, $row:expr, $end:expr) => {
                match $end {
                    "from" => field!($table, $row, from),
                    "to" => field!($table, $row, to),
                    _ => None,
                }
            };
        }
        match path.as_slice() {
            ["music", "spans", "hairpin", i, end] => {
                endpoint!(self.music.spans.as_mut()?.hairpin, i, *end)
            }
            ["music", "spans", "line", i, end] => {
                endpoint!(self.music.spans.as_mut()?.line, i, *end)
            }
            ["music", "spans", "octave_line", i, end] => {
                endpoint!(self.music.spans.as_mut()?.octave_line, i, *end)
            }
            ["music", "spans", "pedal", i, end] => {
                endpoint!(self.music.spans.as_mut()?.pedal, i, *end)
            }
            ["music", "spans", "pedal", i, "changes", j, "at"] => {
                let row = self
                    .music
                    .spans
                    .as_mut()?
                    .pedal
                    .as_mut()?
                    .get_mut(index(i)?)?;
                field!(row.changes, j, at)
            }
            ["music", "routes", "target", i, "at"] => {
                field!(self.music.routes.as_mut()?.target, i, at)
            }
            ["music", "routes", "jump", i, "at"] => field!(self.music.routes.as_mut()?.jump, i, at),
            ["music", "omissions", i, end] => {
                let Omission::Range(row) = self.music.omissions.as_mut()?.get_mut(index(i)?)?
                else {
                    return None;
                };
                match *end {
                    "from" => Some(&mut row.from),
                    "to" => Some(&mut row.to),
                    _ => None,
                }
            }
            ["appearance", "clef", i, "of"] => field!(self.appearance.as_mut()?.clef, i, of),
            ["appearance", "key", i, "of"] => field!(self.appearance.as_mut()?.key, i, of),
            _ => None,
        }
    }
}
