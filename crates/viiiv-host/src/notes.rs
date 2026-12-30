use std::cmp::min;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use viiiv_core::RowId;
use viiiv_plugin_host::{Note, PluginId, RowNotes, Skipped, byte_range};

use crate::desk::Reported;
use crate::session::CONFLICT;

/// Of one script, with those that are only there for an undo.
const MAX_NOTES: usize = 10_000;
const MAX_NOTE_BYTES: usize = 16 << 20;
/// Texts of one row that somebody may come back to with undo and redo.
const MAX_VERSIONS: usize = 8;
/// Why a check left lines out.
const MAX_REASONS: usize = 8;
const MAX_PAGE: usize = 200;

const TOO_MANY: &str =
    "there are too many issues and suggestions. Accept or dismiss some of them first";

/// What a plugin says about a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoteView {
    /// Never used again, not even after the script was closed. A later note has a higher one.
    pub id: u64,
    pub plugin: PluginId,
    pub category: String,
    /// In UTF-16, in the text that comes with it.
    pub start: u32,
    pub end: u32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
}

impl NoteView {
    fn kind(&self) -> NoteKind {
        match self.replacement {
            Some(_) => NoteKind::Suggestion,
            None => NoteKind::Issue,
        }
    }

    fn bytes(&self) -> usize {
        self.message.len() + self.replacement.as_ref().map_or(0, String::len)
    }

    /// Whether only one of both can be accepted.
    fn overlaps(&self, other: &Self) -> bool {
        // What is only added has no width, but still belongs to a range around it.
        self.start == other.start || (self.start < other.end && other.start < self.end)
    }

    fn is_whole_row(&self) -> bool {
        self.replacement.is_none() && self.start == self.end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteKind {
    Issue,
    Suggestion,
}

/// What a person accepts or dismisses.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Chosen {
    One {
        row: RowId,
        id: u64,
    },
    All {
        #[serde(flatten)]
        filter: NoteFilter,
        /// The highest id that the person was shown. Later ones stay.
        last: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteFilter {
    pub kind: NoteKind,
    /// Nothing for every category.
    #[serde(default)]
    pub category: Option<String>,
}

impl NoteFilter {
    fn takes(&self, note: &NoteView) -> bool {
        note.kind() == self.kind && self.is_category(note)
    }

    fn is_category(&self, note: &NoteView) -> bool {
        let category = self.category.as_ref();
        category.is_none_or(|category| *category == note.category)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotesQuery {
    #[serde(flatten)]
    pub filter: NoteFilter,
    pub start: usize,
    pub count: usize,
}

/// A part of the list of all notes of one kind, in the order of the script.
#[derive(Default, Serialize)]
pub struct NotesPage {
    pub start: usize,
    pub total: usize,
    /// The highest id of all that the filter takes.
    pub last: u64,
    /// All that this kind of notes has.
    pub categories: Vec<String>,
    pub notes: Vec<ListedNote>,
}

#[derive(Serialize)]
pub struct ListedNote {
    /// The place of the row in the script.
    pub index: usize,
    pub row: RowId,
    pub text: Box<str>,
    pub note: NoteView,
}

/// How much there is to review, and the last check of each plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Review {
    pub issues: usize,
    pub suggestions: usize,
    pub checks: Vec<CheckView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    /// A later one has a higher number.
    pub number: u64,
    pub plugin: PluginId,
    pub title: String,
    pub state: CheckState,
    /// Rows that it is through with.
    pub done: usize,
    pub total: usize,
    pub skipped: Vec<SkippedView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Lines that a check left out for the same reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SkippedView {
    pub reason: String,
    pub count: usize,
}

impl CheckView {
    pub(crate) fn skip(&mut self, skipped: Skipped) {
        let Skipped { reason, count } = skipped;
        if let Some(known) = self.skipped.iter_mut().find(|it| it.reason == reason) {
            known.count = known.count.saturating_add(count);
        } else if count > 0 && self.skipped.len() < MAX_REASONS {
            self.skipped.push(SkippedView { reason, count });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckState {
    Running,
    Done,
    Stopped,
    Failed,
}

/// The notes about one text of a row. They say nothing about any other text.
struct Version {
    text: Box<str>,
    notes: Vec<NoteView>,
}

#[derive(Default)]
struct Noted {
    /// The newest comes last.
    versions: Vec<Version>,
    /// The version of the text that the row has now.
    current: Option<usize>,
}

impl Noted {
    fn notes(&self) -> &[NoteView] {
        let current = self.current.and_then(|at| self.versions.get(at));
        current.map_or(&[], |version| &version.notes)
    }

    fn put(&mut self, version: Version) {
        self.versions.retain(|old| old.text != version.text);
        if self.versions.len() == MAX_VERSIONS {
            self.versions.remove(0);
        }
        self.versions.push(version);
    }
}

#[derive(Clone, Copy, Default)]
struct Size {
    notes: usize,
    bytes: usize,
}

impl Size {
    fn of<'a>(notes: impl Iterator<Item = &'a NoteView>) -> Self {
        notes.fold(Self::default(), |size, note| Self {
            notes: size.notes + 1,
            bytes: size.bytes + note.bytes(),
        })
    }

    fn fits_with(self, other: Self) -> bool {
        self.notes + other.notes <= MAX_NOTES && self.bytes + other.bytes <= MAX_NOTE_BYTES
    }
}

/// What plugins say about the rows of an open script. It can be made again, so it is never saved.
/// A note counts only while the row has the very text that it is about, so a changed row needs no clean-up,
/// and an undo brings its notes back.
pub(crate) struct Notes {
    rows: HashMap<RowId, Noted>,
    size: Size,
    issues: usize,
    suggestions: usize,
    next_id: u64,
    pub(crate) checks: BTreeMap<PluginId, CheckView>,
}

impl Notes {
    pub(crate) fn new() -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        Self {
            rows: HashMap::new(),
            size: Size::default(),
            issues: 0,
            suggestions: 0,
            // Micros still fit into a number of JavaScript.
            next_id: since.map_or(0, |since| since.as_micros() as u64),
            checks: BTreeMap::new(),
        }
    }

    pub(crate) fn review(&self) -> Review {
        Review {
            issues: self.issues,
            suggestions: self.suggestions,
            checks: self.checks.values().cloned().collect(),
        }
    }

    pub(crate) fn of(&self, row: RowId) -> &[NoteView] {
        self.rows.get(&row).map_or(&[], Noted::notes)
    }

    /// Takes the place of what the plugin said about the same text in the category.
    pub(crate) fn write(&mut self, plugin: &PluginId, found: RowNotes) -> Reported<()> {
        let RowNotes {
            row,
            text,
            category,
            notes,
        } = found;
        let known = self.rows.get(&row);
        if notes.is_empty() && known.is_none() {
            return Ok(());
        }
        let known = known.and_then(|noted| noted.versions.iter().find(|it| it.text == text));
        let mut all = known.map_or_else(Vec::new, |version| version.notes.clone());
        all.retain(|note| note.plugin != *plugin || note.category != category);
        for note in notes {
            let Note {
                start,
                end,
                message,
                replacement,
            } = note;
            self.next_id += 1;
            all.push(NoteView {
                id: self.next_id,
                plugin: plugin.clone(),
                category: category.clone(),
                start,
                end,
                message,
                replacement,
            });
        }
        all.sort_by_key(|note| (note.start, note.id));
        self.make_room(row, &text, Size::of(all.iter()))?;
        self.change(row, |noted| {
            let notes = all;
            noted.put(Version { text, notes });
        });
        Ok(())
    }

    /// The row has another text now, or none at all.
    pub(crate) fn follow(&mut self, row: RowId, text: Option<&str>) {
        if !self.rows.contains_key(&row) {
            return;
        }
        self.count(row, false);
        if let Some(noted) = self.rows.get_mut(&row) {
            let mut versions = noted.versions.iter();
            noted.current = versions.position(|version| Some(&*version.text) == text);
        }
        self.count(row, true);
    }

    /// The new texts of the rows with the chosen suggestions. Those that overlap an earlier one are left out.
    /// What the plugins say about the rest of these rows is known for the new texts from now on.
    pub(crate) fn accept(&mut self, chosen: &Chosen) -> Reported<Vec<(RowId, Box<str>)>> {
        let mut changes = Vec::new();
        for (row, ids) in self.choose(chosen) {
            let Some(noted) = self.rows.get(&row) else {
                continue;
            };
            let Some(version) = noted.current.map(|at| &noted.versions[at]) else {
                continue;
            };
            if let Some(next) = version.accept(&ids) {
                changes.push((row, next));
            }
        }
        if changes.is_empty() {
            return Err(CONFLICT.to_owned());
        }
        let mut texts = Vec::with_capacity(changes.len());
        for (row, next) in changes {
            texts.push((row, next.text.clone()));
            // Without room the row only loses its other notes.
            let size = Size::of(next.notes.iter());
            if self.make_room(row, &next.text, size).is_ok() {
                self.change(row, |noted| noted.put(next));
            }
        }
        Ok(texts)
    }

    pub(crate) fn dismiss(&mut self, chosen: &Chosen) -> Reported<()> {
        let found = self.choose(chosen);
        if found.is_empty() {
            return Err(CONFLICT.to_owned());
        }
        for (row, ids) in found {
            self.change(row, |noted| {
                for version in &mut noted.versions {
                    version.notes.retain(|note| !ids.contains(&note.id));
                }
            });
        }
        Ok(())
    }

    fn choose(&self, chosen: &Chosen) -> Vec<(RowId, Vec<u64>)> {
        match chosen {
            Chosen::One { row, id } => {
                let is_there = self.of(*row).iter().any(|note| note.id == *id);
                is_there.then(|| (*row, vec![*id])).into_iter().collect()
            }
            Chosen::All { filter, last } => {
                self.found(|note| filter.takes(note) && note.id <= *last)
            }
        }
    }

    fn found(&self, is_wanted: impl Fn(&NoteView) -> bool) -> Vec<(RowId, Vec<u64>)> {
        let rows = self.rows.iter().filter_map(|(row, noted)| {
            let notes = noted.notes().iter().filter(|note| is_wanted(note));
            let ids: Vec<_> = notes.map(|note| note.id).collect();
            (!ids.is_empty()).then_some((*row, ids))
        });
        rows.collect()
    }

    pub(crate) fn list(&self, filter: &NoteFilter, order: Arc<Vec<RowId>>) -> Listing {
        let notes = self.rows.values().flat_map(Noted::notes);
        let same_kind = notes.filter(|note| note.kind() == filter.kind);
        let mut categories: Vec<_> = same_kind.map(|note| note.category.as_str()).collect();
        categories.sort_unstable();
        categories.dedup();
        Listing {
            order,
            categories: categories.into_iter().map(str::to_owned).collect(),
            found: self.found(|note| filter.takes(note)).into_iter().collect(),
        }
    }

    /// Whether there is room once this takes the place of what is known for the same text.
    fn has_room(&self, row: RowId, text: &str, size: Size) -> bool {
        let versions = self.rows.get(&row).map_or(&[][..], |noted| &noted.versions);
        let replaced = versions.iter().filter(|version| &*version.text == text);
        let replaced = Size::of(replaced.flat_map(|version| &version.notes));
        let left = Size {
            notes: self.size.notes.saturating_sub(replaced.notes),
            bytes: self.size.bytes.saturating_sub(replaced.bytes),
        };
        left.fits_with(size)
    }

    /// Forgets what is only there for an undo if there is not enough room.
    fn make_room(&mut self, row: RowId, text: &str, size: Size) -> Reported<()> {
        if self.has_room(row, text, size) {
            return Ok(());
        }
        for noted in self.rows.values_mut() {
            let current = noted.current.take();
            let version = current.map(|at| noted.versions.swap_remove(at));
            noted.versions.clear();
            if let Some(version) = version.filter(|version| !version.notes.is_empty()) {
                noted.versions.push(version);
                noted.current = Some(0);
            }
        }
        self.rows.retain(|_, noted| noted.current.is_some());
        let rows = self.rows.values();
        let versions = rows.flat_map(|noted| &noted.versions);
        self.size = Size::of(versions.flat_map(|version| &version.notes));
        if self.has_room(row, text, size) {
            Ok(())
        } else {
            Err(TOO_MANY.to_owned())
        }
    }

    /// The text of the row stays the same meanwhile.
    fn change(&mut self, row: RowId, change: impl FnOnce(&mut Noted)) {
        self.count(row, false);
        let noted = self.rows.entry(row).or_default();
        let current = noted.current.map(|at| noted.versions[at].text.clone());
        change(noted);
        let mut versions = noted.versions.iter();
        noted.current = versions.position(|version| Some(&version.text) == current.as_ref());
        self.count(row, true);
    }

    /// Adds or takes away what the row counts.
    fn count(&mut self, row: RowId, is_added: bool) {
        let Some(noted) = self.rows.get(&row) else {
            return;
        };
        let current = noted.notes();
        let suggestions = current
            .iter()
            .filter(|it| it.kind() == NoteKind::Suggestion);
        let suggestions = suggestions.count();
        let issues = current.len() - suggestions;
        let size = Size::of(noted.versions.iter().flat_map(|version| &version.notes));
        let parts = [
            (&mut self.issues, issues),
            (&mut self.suggestions, suggestions),
            (&mut self.size.notes, size.notes),
            (&mut self.size.bytes, size.bytes),
        ];
        for (total, part) in parts {
            *total = if is_added {
                *total + part
            } else {
                total.saturating_sub(part)
            };
        }
    }
}

impl Version {
    /// The text with the suggestions, and what the other notes say about it.
    fn accept(&self, ids: &[u64]) -> Option<Self> {
        let mut accepted: Vec<&NoteView> = Vec::new();
        let mut text = String::new();
        let mut at = 0;
        // They come in the order of their ranges.
        for note in self.notes.iter().filter(|note| ids.contains(&note.id)) {
            let Some(replacement) = &note.replacement else {
                continue;
            };
            if accepted.iter().any(|other| other.overlaps(note)) {
                continue;
            }
            let range = byte_range(&self.text, note.start, note.end)?;
            text.push_str(self.text.get(at..range.start)?);
            text.push_str(replacement);
            at = range.end;
            accepted.push(note);
        }
        if accepted.is_empty() {
            return None;
        }
        text.push_str(self.text.get(at..)?);
        let is_left = |note: &&NoteView| {
            !note.is_whole_row() && !accepted.iter().any(|other| other.overlaps(note))
        };
        let notes = self.notes.iter().filter(is_left).map(|note| {
            let before = accepted.iter().filter(|other| other.start < note.start);
            let moved: i64 = before
                .map(|other| {
                    let new = other.replacement.as_deref().unwrap_or_default();
                    new.encode_utf16().count() as i64 - i64::from(other.end - other.start)
                })
                .sum();
            let place = |at: u32| (i64::from(at) + moved) as u32;
            NoteView {
                start: place(note.start),
                end: place(note.end),
                ..note.clone()
            }
        });
        let notes = notes.collect();
        Some(Self {
            text: text.into(),
            notes,
        })
    }
}

/// The notes of a query, which are put in order without the script.
pub(crate) struct Listing {
    order: Arc<Vec<RowId>>,
    categories: Vec<String>,
    found: HashMap<RowId, Vec<u64>>,
}

impl Listing {
    /// The page without its notes, and where to find these.
    pub(crate) fn page(self, start: usize, count: usize) -> (NotesPage, Vec<(usize, RowId, u64)>) {
        let last = self.found.values().flatten().max().copied();
        let total = self.found.values().map(Vec::len).sum();
        let start = min(start, total);
        let rows = self.order.iter().enumerate();
        let places = rows.filter_map(|(index, row)| Some((index, *row, self.found.get(row)?)));
        let places =
            places.flat_map(|(index, row, ids)| ids.iter().map(move |id| (index, row, *id)));
        let places = places.skip(start).take(count.min(MAX_PAGE)).collect();
        let page = NotesPage {
            start,
            total,
            last: last.unwrap_or(0),
            categories: self.categories,
            notes: Vec::new(),
        };
        (page, places)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: RowId = RowId(1);

    fn plugin() -> PluginId {
        "viiiv.test".to_owned().try_into().unwrap()
    }

    fn note(start: u32, end: u32, replacement: Option<&str>) -> Note {
        Note {
            start,
            end,
            message: "why".into(),
            replacement: replacement.map(Into::into),
        }
    }

    fn found(row: RowId, text: &str, category: &str, notes: Vec<Note>) -> RowNotes {
        RowNotes {
            row,
            text: text.into(),
            category: category.into(),
            notes,
        }
    }

    fn write(notes: &mut Notes, text: &str, category: &str, all: Vec<Note>) {
        let found = found(ROW, text, category, all);
        notes.write(&plugin(), found).unwrap();
        notes.follow(ROW, Some(text));
    }

    fn places(notes: &Notes) -> Vec<(u32, u32)> {
        let notes = notes.of(ROW).iter();
        notes.map(|note| (note.start, note.end)).collect()
    }

    fn all() -> Chosen {
        Chosen::All {
            filter: NoteFilter {
                kind: NoteKind::Suggestion,
                category: None,
            },
            last: u64::MAX,
        }
    }

    #[test]
    fn what_is_left_moves_with_the_text() {
        let mut notes = Notes::new();
        let typos = vec![
            note(0, 1, Some("🎤🎤")),
            note(2, 4, Some("")),
            note(3, 5, Some("x")),
        ];
        write(&mut notes, "abcdefg", "Typos", typos);
        write(
            &mut notes,
            "abcdefg",
            "Style",
            vec![note(5, 6, None), note(0, 0, None)],
        );
        assert_eq!((notes.issues, notes.suggestions), (2, 3));
        let first = notes.of(ROW).iter().find(|note| note.end == 1).unwrap().id;
        let texts = notes.accept(&Chosen::One {
            row: ROW,
            id: first,
        });
        assert_eq!(texts.unwrap(), [(ROW, "🎤🎤bcdefg".into())]);
        assert_eq!(notes.suggestions, 3, "nothing is committed yet");
        notes.follow(ROW, Some("🎤🎤bcdefg"));
        assert_eq!(places(&notes), [(5, 7), (6, 8), (8, 9)]);
        assert_eq!((notes.issues, notes.suggestions), (1, 2));

        let texts = notes.accept(&all()).unwrap();
        assert_eq!(
            texts[0].1,
            "🎤🎤befg".into(),
            "the earlier one of two that overlap"
        );
        notes.follow(ROW, Some("🎤🎤befg"));
        assert_eq!(places(&notes), [(6, 7)]);
        notes.follow(ROW, Some("abcdefg"));
        assert_eq!((notes.issues, notes.suggestions), (2, 3));
        notes.follow(ROW, None);
        assert_eq!((notes.issues, notes.suggestions), (0, 0));
        assert!(notes.accept(&all()).is_err());
    }

    #[test]
    fn an_addition_inside_of_a_range_is_never_accepted_with_it() {
        const TEXT: &str = "abcdefg";
        let noted = || {
            let mut notes = Notes::new();
            let both = vec![note(0, 5, Some("ZZ")), note(3, 3, Some("X"))];
            write(&mut notes, TEXT, "Typos", both);
            let ids: Vec<_> = notes.of(ROW).iter().map(|note| note.id).collect();
            let one = |id| Chosen::One { row: ROW, id };
            (notes, one(ids[0]), one(ids[1]))
        };

        let (mut notes, range, addition) = noted();
        assert_eq!(notes.accept(&addition).unwrap(), [(ROW, "abcXdefg".into())]);
        notes.follow(ROW, Some("abcXdefg"));
        assert!(notes.of(ROW).is_empty());
        assert!(notes.accept(&range).is_err());

        for is_all in [true, false] {
            let (mut notes, range, _) = noted();
            let chosen = if is_all { all() } else { range };
            assert_eq!(notes.accept(&chosen).unwrap(), [(ROW, "ZZfg".into())]);
            notes.follow(ROW, Some("ZZfg"));
            assert!(notes.of(ROW).is_empty());
        }

        let mut notes = Notes::new();
        let beside = vec![note(0, 3, Some("Z")), note(3, 3, Some("X"))];
        write(&mut notes, TEXT, "Typos", beside);
        assert_eq!(notes.accept(&all()).unwrap(), [(ROW, "ZXdefg".into())]);
    }

    #[test]
    fn a_new_check_replaces_only_its_own_category() {
        let mut notes = Notes::new();
        write(&mut notes, "abc", "Typos", vec![note(0, 1, None)]);
        write(&mut notes, "abc", "Readings", vec![note(1, 2, None)]);
        write(&mut notes, "abc", "Typos", vec![note(2, 3, None)]);
        assert_eq!(places(&notes), [(1, 2), (2, 3)]);
        write(&mut notes, "abc", "Typos", Vec::new());
        assert_eq!(places(&notes), [(1, 2)]);
        assert_eq!((notes.issues, notes.size.notes), (1, 1));
    }

    #[test]
    fn there_is_a_limit_and_what_is_out_of_date_goes_first() {
        let mut notes = Notes::new();
        let some = |row, text: &str| {
            let some = vec![note(0, 1, None); MAX_NOTES / 2];
            found(RowId(row), text, "Typos", some)
        };
        for row in 1..=2 {
            notes.write(&plugin(), some(row, "a")).unwrap();
            notes.follow(RowId(row), Some("a"));
        }
        assert!(notes.write(&plugin(), some(3, "a")).is_err());
        assert_eq!((notes.issues, notes.size.notes), (MAX_NOTES, MAX_NOTES));
        // The same check again needs no room of its own.
        notes.write(&plugin(), some(2, "a")).unwrap();
        assert_eq!((notes.issues, notes.size.notes), (MAX_NOTES, MAX_NOTES));
        notes.follow(RowId(1), Some("b"));
        notes.write(&plugin(), some(3, "a")).unwrap();
        notes.follow(RowId(3), Some("a"));
        assert_eq!((notes.issues, notes.size.notes), (MAX_NOTES, MAX_NOTES));
        assert!(notes.of(RowId(1)).is_empty());
    }
}
