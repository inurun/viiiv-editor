//! Finds the rows of a script again in a text that somebody has changed.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

use viiiv_core::Kind;

use crate::notation::Item;

/// How many pairs of rows are compared at most, however much was changed.
const MAX_COMPARED: usize = 1_000_000;
const MIN_REACH: usize = 16;
/// Of a text, from its start and from its end.
const MAX_COMPARED_CHARS: usize = 32;
const SAME_TEXT: u32 = 100;
const SAME_SPEAKER: u32 = 10;

type Key<'a> = (Kind, Option<&'a str>, &'a str);
type KeyOf = for<'a> fn(&'a Item) -> Key<'a>;

fn whole<'a>(item: &'a Item) -> Key<'a> {
    (item.kind, item.speaker, &item.text)
}

fn without_speaker<'a>(item: &'a Item) -> Key<'a> {
    (item.kind, None, &item.text)
}

/// For each of `new`, the place in `old` of the row that it was. The time grows with the length of both,
/// not with their product.
pub(crate) fn match_rows(old: &[Item], new: &[Item]) -> Vec<Option<usize>> {
    let mut matching = Matching {
        old,
        new,
        is_taken: vec![false; old.len()],
        found: vec![None; new.len()],
    };
    matching.pair_ends();
    for key in [whole as KeyOf, without_speaker] {
        matching.pair_unique(key);
        matching.spread(key);
    }
    matching.pair_between();
    for key in [whole as KeyOf, without_speaker] {
        matching.pair_moved(key);
    }
    matching.pair_moved_and_changed();
    matching.found
}

struct Matching<'a> {
    old: &'a [Item<'a>],
    new: &'a [Item<'a>],
    is_taken: Vec<bool>,
    found: Vec<Option<usize>>,
}

impl<'a> Matching<'a> {
    fn pair(&mut self, old: usize, new: usize) {
        self.is_taken[old] = true;
        self.found[new] = Some(old);
    }

    fn left_old(&self) -> impl Iterator<Item = usize> {
        (0..self.old.len()).filter(|at| !self.is_taken[*at])
    }

    fn left_new(&self) -> impl Iterator<Item = usize> {
        (0..self.new.len()).filter(|at| self.found[*at].is_none())
    }

    fn pair_ends(&mut self) {
        let (old, new) = (self.old, self.new);
        let same = old.iter().zip(new).take_while(|(old, new)| old == new);
        let start = same.count();
        (0..start).for_each(|at| self.pair(at, at));
        let rest = old[start..].iter().rev().zip(new[start..].iter().rev());
        let end = rest.take_while(|(old, new)| old == new).count();
        (1..=end).for_each(|at| self.pair(old.len() - at, new.len() - at));
    }

    /// Those that nothing else on either side is like, wherever they have gone.
    fn pair_unique(&mut self, key: KeyOf) {
        #[derive(Default)]
        struct Places {
            old: Option<usize>,
            new: Option<usize>,
            is_repeated: bool,
        }
        let mut places: HashMap<Key, Places> = HashMap::new();
        for at in self.left_old() {
            let place = places.entry(key(&self.old[at])).or_default();
            place.is_repeated |= place.old.replace(at).is_some();
        }
        for at in self.left_new() {
            let place = places.entry(key(&self.new[at])).or_default();
            place.is_repeated |= place.new.replace(at).is_some();
        }
        let pairs: Vec<_> = places
            .into_values()
            .filter(|place| !place.is_repeated)
            .filter_map(|place| place.old.zip(place.new))
            .collect();
        for (old, new) in pairs {
            self.pair(old, new);
        }
    }

    /// Repeated ones are told apart by the row next to them.
    fn spread(&mut self, key: KeyOf) {
        let pair_next = |this: &mut Self, old: Option<usize>, new: usize| {
            if let Some(old) = old
                && this.found[new].is_none()
                && this.is_taken.get(old) == Some(&false)
                && key(&this.old[old]) == key(&this.new[new])
            {
                this.pair(old, new);
            }
        };
        for new in 1..self.new.len() {
            pair_next(self, self.found[new - 1].map(|old| old + 1), new);
        }
        for new in (1..self.new.len()).rev() {
            let old = self.found[new].and_then(|old| old.checked_sub(1));
            pair_next(self, old, new - 1);
        }
    }

    /// What stands between the same rows as before was changed there.
    fn pair_between(&mut self) {
        let mut at = 0;
        while at < self.new.len() {
            if self.found[at].is_some() {
                at += 1;
                continue;
            }
            let start = at;
            let left = self.found[start..].iter().take_while(|it| it.is_none());
            at += left.count();
            // Either neighbour may have moved here from somewhere else.
            let above = start.checked_sub(1).and_then(|above| self.found[above]);
            let from = above.map_or(0, |above| above + 1);
            let free = self.is_taken[from..].iter().take_while(|it| !**it);
            let from = from..from + free.count();
            let below = self.found.get(at).copied().flatten();
            let to = below.unwrap_or(self.old.len());
            let free = self.is_taken[..to].iter().rev().take_while(|it| !**it);
            let to = to - free.count()..to;
            let old: Vec<_> = if from == to {
                from.collect()
            } else {
                from.chain(to).collect()
            };
            let new: Vec<_> = (start..at).collect();
            self.align(&old, &new);
        }
    }

    /// Pairs rows without changing their order, so that they are as alike as possible.
    fn align(&mut self, old: &[usize], new: &[usize]) {
        if old.is_empty() || new.is_empty() {
            return;
        }
        let is_swapped = old.len() < new.len();
        let olds: Vec<_> = old.iter().map(|at| Sketch::of(&self.old[*at])).collect();
        let news: Vec<_> = new.iter().map(|at| Sketch::of(&self.new[*at])).collect();
        let (longs, shorts) = if is_swapped {
            (news, olds)
        } else {
            (olds, news)
        };

        // Only pairs near the diagonal are looked at.
        let reach = (MAX_COMPARED / (2 * (self.old.len() + self.new.len()))).max(MIN_REACH);
        let reach = reach.min(shorts.len());
        let width = 2 * reach + 1;
        let middle = |row: usize| row * shorts.len() / longs.len();
        let place = |row: usize, column: usize| {
            let at = (column + reach).checked_sub(middle(row))?;
            (at < width).then_some(row * width + at)
        };
        let mut scores = vec![0_u32; (longs.len() + 1) * width];
        let mut is_paired = vec![false; scores.len()];
        for row in 1..=longs.len() {
            let first = middle(row).saturating_sub(reach).max(1);
            for column in first..=(middle(row) + reach).min(shorts.len()) {
                let score = |row, column| place(row, column).map_or(0, |at| scores[at]);
                let skipped = score(row - 1, column).max(score(row, column - 1));
                let alike = longs[row - 1].likeness(&shorts[column - 1]);
                let paired = alike.and_then(|alike| {
                    let before = scores[place(row - 1, column - 1)?];
                    Some(before + alike)
                });
                if let Some(at) = place(row, column) {
                    is_paired[at] = paired.is_some_and(|paired| paired > skipped);
                    scores[at] = paired.unwrap_or(0).max(skipped);
                }
            }
        }
        let (mut row, mut column) = (longs.len(), shorts.len());
        while row > 0 && column > 0 {
            let here = place(row, column);
            if here.is_some_and(|at| is_paired[at]) {
                (row, column) = (row - 1, column - 1);
                let (old_at, new_at) = if is_swapped {
                    (column, row)
                } else {
                    (row, column)
                };
                self.pair(old[old_at], new[new_at]);
                continue;
            }
            let score = here.map(|at| scores[at]);
            let is_above = place(row - 1, column).map(|at| scores[at]) == score;
            if is_above {
                row -= 1;
            } else {
                column -= 1;
            }
        }
    }

    /// The first of those that are alike goes with the first.
    fn pair_moved(&mut self, key: KeyOf) {
        let mut left: HashMap<Key, VecDeque<usize>> = HashMap::new();
        for at in self.left_old() {
            left.entry(key(&self.old[at])).or_default().push_back(at);
        }
        let new: Vec<_> = self.left_new().collect();
        for new in new {
            let old = left.get_mut(&key(&self.new[new]));
            if let Some(old) = old.and_then(VecDeque::pop_front) {
                self.pair(old, new);
            }
        }
    }

    fn pair_moved_and_changed(&mut self) {
        let mut old: Vec<_> = self.left_old().collect();
        let new: Vec<_> = self.left_new().collect();
        if old.is_empty() || new.is_empty() || old.len() * new.len() > MAX_COMPARED {
            return;
        }
        let sketches: HashMap<_, _> = old
            .iter()
            .map(|at| (*at, Sketch::of(&self.old[*at])))
            .collect();
        for new in new {
            let sketch = Sketch::of(&self.new[new]);
            let alike = old.iter().enumerate().filter_map(|(place, old)| {
                let alike = sketch.likeness(&sketches[old])?;
                (alike * 2 >= SAME_TEXT).then_some((alike, place))
            });
            // The first of the best.
            let best = alike.max_by_key(|(alike, place)| (*alike, std::cmp::Reverse(*place)));
            if let Some((_, place)) = best {
                self.pair(old.remove(place), new);
            }
        }
    }
}

/// Enough of a row to tell how much it is like another one.
struct Sketch<'a> {
    kind: Kind,
    speaker: Option<&'a str>,
    /// The pairs of neighbouring characters, in order.
    pairs: Vec<u16>,
}

impl<'a> Sketch<'a> {
    fn of(item: &'a Item) -> Self {
        let text = &item.text;
        let is_long = text.char_indices().nth(2 * MAX_COMPARED_CHARS).is_some();
        let mut pairs = Vec::new();
        if is_long {
            let end = text.char_indices().rev().nth(MAX_COMPARED_CHARS - 1);
            let start = text.char_indices().nth(MAX_COMPARED_CHARS);
            let (start, end) = (start.map_or(0, |it| it.0), end.map_or(0, |it| it.0));
            add_pairs(&text[..start], &mut pairs);
            add_pairs(&text[end..], &mut pairs);
        } else {
            add_pairs(text, &mut pairs);
        }
        pairs.sort_unstable();
        Self {
            kind: item.kind,
            speaker: item.speaker,
            pairs,
        }
    }

    /// Up to `SAME_TEXT`.
    fn text_likeness(&self, other: &Self) -> u32 {
        let (mut a, mut b) = (self.pairs.iter().peekable(), other.pairs.iter().peekable());
        let mut same = 0;
        while let (Some(x), Some(y)) = (a.peek(), b.peek()) {
            let order = x.cmp(y);
            same += u32::from(order.is_eq());
            if order.is_le() {
                a.next();
            }
            if order.is_ge() {
                b.next();
            }
        }
        let all = (self.pairs.len() + other.pairs.len()).max(1) as u32;
        2 * same * SAME_TEXT / all
    }

    /// Nothing if one cannot become the other. Even those without anything in common are rather one row
    /// that was written anew.
    fn likeness(&self, other: &Self) -> Option<u32> {
        let speaker = u32::from(self.speaker == other.speaker) * SAME_SPEAKER;
        (self.kind == other.kind).then(|| 1 + speaker + self.text_likeness(other))
    }
}

/// The ends count too, so a single character makes pairs.
fn add_pairs(text: &str, pairs: &mut Vec<u16>) {
    let hasher = BuildHasherDefault::<DefaultHasher>::default();
    let mut before = None;
    for next in text.chars().map(Some).chain([None]) {
        pairs.push(hasher.hash_one((before, next)) as u16);
        before = next;
    }
}

/// Those of `places` that can stay while the others move. As many as possible.
pub(crate) fn staying(places: &[usize]) -> Vec<bool> {
    // The last place of the best run of each length, and what comes before each in its run.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; places.len()];
    for (at, place) in places.iter().enumerate() {
        let length = ends.partition_point(|end| places[*end] < *place);
        before[at] = length.checked_sub(1).map(|length| ends[length]);
        if length == ends.len() {
            ends.push(at);
        } else {
            ends[length] = at;
        }
    }
    let mut stays = vec![false; places.len()];
    let mut next = ends.last().copied();
    while let Some(at) = next {
        stays[at] = true;
        next = before[at];
    }
    stays
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// `a|text` has a speaker and `#text` is a section.
    fn items(rows: &[&'static str]) -> Vec<Item<'static>> {
        let item = |row: &&'static str| {
            let (kind, row) = match row.strip_prefix('#') {
                Some(text) => (Kind::Section, text),
                None => (Kind::Line, *row),
            };
            let (speaker, text) = match row.split_once('|') {
                Some((speaker, text)) => (Some(speaker), text),
                None => (None, row),
            };
            Item {
                kind,
                speaker,
                text: text.into(),
            }
        };
        rows.iter().map(item).collect()
    }

    fn found(old: &[&'static str], new: &[&'static str]) -> Vec<Option<usize>> {
        match_rows(&items(old), &items(new))
    }

    #[test]
    fn a_row_is_found_again_after_any_one_change() {
        let old = [
            "#start",
            "a|yes",
            "b|hello there",
            "a|yes",
            "b|good bye",
            "a|yes",
        ];
        let is = |new: &[&'static str], expected: &[i32]| {
            let expected: Vec<_> = expected
                .iter()
                .map(|at| usize::try_from(*at).ok())
                .collect();
            assert_eq!(found(&old, new), expected, "{new:?}");
        };
        is(&old, &[0, 1, 2, 3, 4, 5]);
        is(
            &["#start", "b|hello there", "a|yes", "b|good bye", "a|yes"],
            &[0, 2, 3, 4, 5],
        );
        is(
            &["#start", "a|yes", "b|hello there", "b|good bye", "a|yes"],
            &[0, 1, 2, 4, 5],
        );
        is(
            &[
                "#start",
                "a|yes",
                "a|hello there",
                "a|yes",
                "b|good bye",
                "a|yes",
            ],
            &[0, 1, 2, 3, 4, 5],
        );
        is(
            &[
                "#start",
                "a|yes",
                "b|hello you",
                "a|yes",
                "b|good bye",
                "a|yes",
            ],
            &[0, 1, 2, 3, 4, 5],
        );
        is(
            &[
                "#start",
                "a|yes",
                "b|new",
                "b|hello there",
                "a|yes",
                "b|good bye",
                "a|yes",
            ],
            &[0, 1, -1, 2, 3, 4, 5],
        );
        is(
            &[
                "#start",
                "b|good bye",
                "a|yes",
                "a|yes",
                "b|hello there",
                "a|yes",
            ],
            &[0, 4, 3, 1, 2, 5],
        );
        is(
            &[
                "b|good night",
                "#start",
                "a|yes",
                "b|hello there",
                "a|yes",
                "a|yes",
            ],
            &[4, 0, 1, 2, 3, 5],
        );
        is(&[], &[]);
        assert_eq!(found(&[], &old), [None; 6]);
    }

    #[test]
    fn changed_rows_keep_their_order_and_kind() {
        assert_eq!(
            found(&["one apple", "two pears"], &["two pear", "x"]),
            [Some(1), None]
        );
        assert_eq!(found(&["a"], &["entirely different"]), [Some(0)]);
        assert_eq!(found(&["a"], &["#a"]), [None]);
        let crossed = found(&["#a", "b"], &["c", "#d"]);
        assert_eq!(crossed.iter().flatten().count(), 1);
        let old = ["moved", "one", "two", "three", "four"];
        let new = ["one", "zwei", "three", "moved", "vier"];
        let expected = [1, 2, 3, 0, 4].map(Some);
        assert_eq!(found(&old, &new), expected, "next to a moved row too");
    }

    #[test]
    fn no_row_is_found_twice_however_much_changes() {
        let mut seed = 7_u32;
        let mut random = |max: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % max
        };
        const ROWS: [&str; 7] = ["a|yes", "yes", "b|yes", "#yes", "a|yes sir", "no", ""];
        for _ in 0..2_000 {
            let (old, new) = (random(9), random(9));
            let old: Vec<_> = (0..old).map(|_| ROWS[random(ROWS.len())]).collect();
            let new: Vec<_> = (0..new).map(|_| ROWS[random(ROWS.len())]).collect();
            let found = found(&old, &new);
            let mut taken: Vec<_> = found.iter().flatten().collect();
            taken.sort_unstable();
            assert!(
                taken.is_sorted_by(|a, b| a < b),
                "{old:?} {new:?} {found:?}"
            );
            for (new, old_at) in new.iter().zip(&found) {
                let is_section = |row: &str| row.starts_with('#');
                assert!(old_at.is_none_or(|at| is_section(old[at]) == is_section(new)));
            }
        }
    }

    #[test]
    fn a_large_script_that_is_written_anew_takes_no_long_time() {
        let make = |word: &str| -> Vec<Item<'static>> {
            let text = |at: usize| format!("{word} {} {}", at % 7, "x".repeat(100)).into();
            let item = |at| Item {
                kind: Kind::Line,
                speaker: None,
                text: text(at),
            };
            (0..10_000).map(item).collect()
        };
        let start = Instant::now();
        let found = match_rows(&make("one"), &make("two"));
        assert!(found.iter().filter(|it| it.is_some()).count() > 9_500);
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn as_many_as_possible_stay() {
        let count = |places: &[usize]| staying(places).iter().filter(|it| **it).count();
        assert_eq!(staying(&[0, 3, 1, 2]), [true, false, true, true]);
        assert_eq!(count(&[4, 3, 2, 1]), 1);
        assert_eq!(count(&[]), 0);
        assert_eq!(count(&[5, 0, 1, 6, 2, 7]), 4);
    }
}
