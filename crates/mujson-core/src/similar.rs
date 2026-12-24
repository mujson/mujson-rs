//! The search for the word that the author may have meant.

/// The work of all searches for one file, in letters compared. A score can have a hundred thousand
/// names, and a hundred of its errors can look for one.
const MAX_WORK: usize = 50_000_000;
/// Longer words are not compared.
const MAX_LENGTH: usize = 128;

/// Finds similar words until its work is used up. From then on it finds none: a word is offered
/// only when it was compared with all the others.
pub(crate) struct Search {
    work: usize,
    written: Vec<char>,
    word: Vec<char>,
    /// The last three rows of the table of distances.
    rows: [Vec<usize>; 3],
}

impl Default for Search {
    fn default() -> Self {
        Self {
            work: MAX_WORK,
            written: Vec::new(),
            word: Vec::new(),
            rows: Default::default(),
        }
    }
}

impl Search {
    /// The words that differ from the written one by little, the nearest first. Words with other
    /// digits are other numbers and not other spellings.
    pub(crate) fn near<'a>(
        &mut self,
        written: &str,
        words: impl IntoIterator<Item = &'a str>,
    ) -> Vec<&'a str> {
        let mut found = Vec::new();
        for word in words {
            if let Some(distance) = self.distance(written, word) {
                found.push((distance, word));
            }
            if self.work == 0 {
                return Vec::new();
            }
        }
        found.sort_by_key(|&(distance, _)| distance);
        found.into_iter().map(|(_, word)| word).collect()
    }

    /// The one nearest name, when no other is as near.
    pub(crate) fn nearest<'a>(
        &mut self,
        written: &str,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Option<&'a str> {
        let mut best = None::<(usize, &str)>;
        let mut single = true;
        for name in names {
            let distance = self.distance(written, name);
            if self.work == 0 {
                return None;
            }
            let Some(distance) = distance else {
                continue;
            };
            match best {
                Some((least, _)) if least < distance => {}
                Some((least, _)) if least == distance => single = false,
                _ => (best, single) = (Some((distance, name)), true),
            }
        }
        best.filter(|_| single).map(|(_, name)| name)
    }

    /// The number of letters to insert, remove, replace or exchange, when it is small against the
    /// length of the words. Upper and lower case count as the same.
    fn distance(&mut self, a: &str, b: &str) -> Option<usize> {
        let longest = a.len().max(b.len());
        let limit = 1.max(longest.min(12) / 3);
        self.work = self.work.saturating_sub(1);
        // A letter has at most four bytes.
        if longest > MAX_LENGTH || a.len().abs_diff(b.len()) > 4 * limit {
            return None;
        }
        self.work = self.work.saturating_sub(longest);
        let digits = |text: &'_ str| text.bytes().filter(u8::is_ascii_digit).collect::<Vec<_>>();
        if self.work == 0 || digits(a) != digits(b) {
            return None;
        }
        for (letters, text) in [(&mut self.written, a), (&mut self.word, b)] {
            letters.clear();
            letters.extend(text.chars().flat_map(char::to_lowercase));
        }
        let (a, b) = (&self.written, &self.word);
        if a.len().abs_diff(b.len()) > limit {
            return None;
        }
        // Only the cells near the diagonal can hold a distance within the limit.
        let beyond = limit + 1;
        let [before, last, row] = &mut self.rows;
        for cells in [&mut *before, &mut *last, &mut *row] {
            cells.clear();
            cells.resize(b.len() + 1, beyond);
        }
        for (j, cell) in last.iter_mut().enumerate().take(limit + 1) {
            *cell = j;
        }
        for i in 0..a.len() {
            row.fill(beyond);
            if i < limit {
                row[0] = i + 1;
            }
            let near = i.saturating_sub(limit)..b.len().min(i + limit + 1);
            self.work = self.work.saturating_sub(near.len());
            for j in near {
                let mut least = (last[j] + usize::from(a[i] != b[j]))
                    .min(last[j + 1] + 1)
                    .min(row[j] + 1);
                if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                    least = least.min(before[j - 1] + 1);
                }
                row[j + 1] = least.min(beyond);
            }
            if last.iter().chain(row.iter()).all(|&cell| cell >= beyond) {
                return None;
            }
            std::mem::swap(before, last);
            std::mem::swap(last, row);
        }
        let distance = last[b.len()];
        (distance <= limit && distance < a.len().max(b.len())).then_some(distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_are_near_and_no_other_number() {
        let near = |a, b| Search::default().distance(a, b).is_some();
        assert!(near("8ve", "8va") && near("zz", "z") && near("Staccato", "staccato"));
        assert!(near("stacato", "staccato") && near("colro", "color"));
        assert!(!near("n1", "n2") && !near("x", "y") && !near("5", "4") && !near("slur", "tie"));
        let nearest = |written| Search::default().nearest(written, ["solo", "sole", "bass"]);
        assert_eq!(nearest("solp"), None);
        assert_eq!(nearest("soloo"), Some("solo"));
    }

    /// The whole table, which the search does not fill.
    fn full(a: &str, b: &str) -> Option<usize> {
        let limit = 1.max(a.len().max(b.len()).min(12) / 3);
        let (a, b) = (a.as_bytes(), b.as_bytes());
        let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..=a.len() {
            for j in 0..=b.len() {
                table[i][j] = match (i, j) {
                    (0, _) | (_, 0) => i + j,
                    _ => (table[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]))
                        .min(table[i - 1][j] + 1)
                        .min(table[i][j - 1] + 1),
                };
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    table[i][j] = table[i][j].min(table[i - 2][j - 2] + 1);
                }
            }
        }
        let distance = table[a.len()][b.len()];
        (distance <= limit && distance < a.len().max(b.len())).then_some(distance)
    }

    #[test]
    fn the_part_of_the_table_near_the_diagonal_is_enough() {
        let mut seed = 7_u32;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % below
        };
        let mut search = Search::default();
        for _ in 0..20_000 {
            let word = |random: &mut dyn FnMut(usize) -> usize| -> String {
                let length = 1 + random(14);
                (0..length).map(|_| ['a', 'b', 'c'][random(3)]).collect()
            };
            let (a, b) = (word(&mut random), word(&mut random));
            assert_eq!(search.distance(&a, &b), full(&a, &b), "{a} {b}");
        }
    }

    #[test]
    fn a_search_ends_when_its_work_is_used_up() {
        let mut search = Search {
            work: 100,
            ..Search::default()
        };
        let names: Vec<_> = (0..100).map(|i| format!("name{}", "x".repeat(i))).collect();
        assert_eq!(
            search.nearest("nam", names.iter().map(String::as_str)),
            None
        );
        assert_eq!(search.nearest("solp", ["solo"]), None);
    }
}
