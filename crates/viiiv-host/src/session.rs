use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde::Serialize;
use tracing::warn;
use viiiv_core::{
    Body, ClientId, Commit, Durability, Edit, Error, ExtValue, FieldEdit, Handled, Kind, Namespace,
    NewRow, Op, Request, Result, Row, RowId, Script, Time, Trouble, TroubleKind, Ver,
};
use viiiv_plugin_host::{PluginId, RowNotes, Text};

use crate::assets::millis;
use crate::desk::Reported;
use crate::notes::{Chosen, ListedNote, Listing, NoteView, Notes, NotesPage, NotesQuery, Review};
use crate::texts;

/// Says what is wrong without a path of this PC, because devices see it too.
pub fn describe(error: &Error) -> Text {
    match error {
        Error::Corrupt { path, reason } => {
            let name = path.file_name().unwrap_or_default();
            texts::corrupt(&name.display().to_string(), reason)
        }
        Error::InUse(_) => texts::script_in_use(),
        error => error.into(),
    }
}

const MAX_COPIED_ROWS: usize = 10_000;
const MAX_MOVED_ROWS: usize = 10_000;
/// Texts and Ext of one commit, which are in the memory all together.
pub(crate) const MAX_ADDED_BYTES: usize = 16 << 20;
const MAX_WINDOW: usize = 1_000;
const MAX_MATCHES: usize = 100;
/// The latest say what still matters.
const MAX_NOTICES: usize = 8;
/// Of the outline, which a person looks through at once.
const MAX_SECTIONS: usize = 1_000;
/// Rows of one commit that come, go or move, until it is faster to read the order of all.
const MAX_SEARCHED: usize = 1_000;

/// The rows of one commit are numbered in their order.
pub fn last_of(first: RowId, count: u64) -> RowId {
    RowId(first.0 + count - 1)
}

fn bytes_of(ext: &[(Namespace, ExtValue)]) -> usize {
    ext.iter().map(|(_, value)| value.as_json().len()).sum()
}

pub(crate) fn added_bytes(edits: &[Edit]) -> usize {
    let bytes = |edit: &Edit| match edit {
        Edit::Insert { rows, .. } => {
            let rows = rows.iter();
            rows.map(|row| row.text.len() + bytes_of(&row.ext)).sum()
        }
        Edit::Field(FieldEdit::SetText { text, .. }) => text.len(),
        Edit::Field(FieldEdit::SetExt { value, .. }) => value.as_json().len(),
        _ => 0,
    };
    edits.iter().map(bytes).sum()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RowView {
    pub id: RowId,
    pub kind: Kind,
    pub text: Box<str>,
    #[serde(skip_serializing_if = "Time::is_unset")]
    pub time: Time,
    /// In the order of their places in the text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<NoteView>,
}

#[derive(Default, Serialize)]
pub struct Window {
    pub ver: Ver,
    pub start: usize,
    pub total: usize,
    pub rows: Vec<RowView>,
    pub review: Review,
    pub notices: Vec<Notice>,
}

/// What a person should know about files that something other than viiiv has written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// A later one has a higher number, also after the script was opened again.
    pub number: u64,
    pub text: Text,
}

#[derive(Serialize)]
pub struct Match {
    index: usize,
    id: RowId,
    pub text: Box<str>,
}

pub struct Session {
    dir: PathBuf,
    script: Script,
    order: Arc<Vec<RowId>>,
    /// The rows whose text or ext has changed since this was taken. `RowId::SCRIPT` stands for all of them.
    changed: HashSet<RowId>,
    /// When rows came, went, moved or got another text, and for a namespace when any of its ext changed.
    changed_in: HashMap<Option<Namespace>, Ver>,
    /// Nobody knows what has changed before.
    opened_at: Ver,
    pub(crate) notes: Notes,
    notices: Vec<Notice>,
}

impl Session {
    pub fn open(dir: &Path) -> Result<Self> {
        let script = if dir.join("script.jsonl").try_exists()? {
            Script::open(dir, Durability::PowerLoss)?
        } else {
            Script::create(dir, Durability::PowerLoss)?
        };
        let mut session = Self {
            order: Arc::new(script.rows().iter().map(|row| row.id).collect()),
            opened_at: script.ver(),
            script,
            changed: HashSet::new(),
            changed_in: HashMap::new(),
            notes: Notes::new(),
            notices: Vec::new(),
            dir: dir.canonicalize()?,
        };
        session.absorb();
        Ok(session)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn script(&self) -> &Script {
        &self.script
    }

    /// Keeps the ext of the namespace in memory, so reading it needs no file.
    pub fn load(&mut self, ns: &Namespace) -> Result<()> {
        self.script.load(ns)
    }

    /// What is not in memory cannot stay when something else writes an old file over it.
    fn load_all(&mut self) {
        let namespaces: Vec<_> = self.script.namespaces().cloned().collect();
        for ns in namespaces {
            if let Err(error) = self.script.load(&ns) {
                warn!(ns = ns.as_str(), error = %describe(&error), "ext not loaded");
            }
        }
    }

    pub fn window(&self, start: usize, count: usize) -> Window {
        let total = self.order.len();
        let start = start.min(total);
        let ids = self.order[start..].iter().take(count.min(MAX_WINDOW));
        let rows = ids.filter_map(|id| self.row(*id)).collect();
        Window {
            ver: self.script.ver(),
            start,
            total,
            rows,
            review: self.notes.review(),
            notices: self.notices.clone(),
        }
    }

    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    /// The lines that say something, with their places.
    pub(crate) fn lines(&self) -> impl Iterator<Item = (usize, &Row)> {
        let rows = self.order.iter().enumerate();
        let rows = rows.filter_map(|(at, id)| Some((at, self.script.rows().get(*id)?)));
        rows.filter(|(_, row)| row.kind == Kind::Line && !row.text.trim().is_empty())
    }

    pub(crate) fn index_of(&self, id: RowId) -> Option<usize> {
        self.script.rows().get(id)?;
        self.position(id)
    }

    /// What was learned about the row is out of date, or about every row for `RowId::SCRIPT`.
    pub(crate) fn touch(&mut self, id: RowId) {
        if id == RowId::SCRIPT {
            self.changed.clear();
        }
        if !self.changed.contains(&RowId::SCRIPT) {
            self.changed.insert(id);
        }
    }

    pub(crate) fn take_changed(&mut self) -> HashSet<RowId> {
        std::mem::take(&mut self.changed)
    }

    /// Those of `ids` that are not in the script anymore.
    pub fn gone(&self, ids: &[RowId]) -> Vec<RowId> {
        let rows = self.script.rows();
        let gone = ids.iter().filter(|id| rows.get(**id).is_none());
        gone.copied().collect()
    }

    pub fn row(&self, id: RowId) -> Option<RowView> {
        let row = self.script.rows().get(id)?;
        Some(RowView {
            id,
            kind: row.kind,
            text: row.text.clone(),
            time: row.time,
            notes: self.notes.of(id).to_vec(),
        })
    }

    /// Those that are wanted, with their places. Tells how many there are besides `start` and `count`.
    pub(crate) fn pick(
        &self,
        is_wanted: impl Fn(&Row) -> bool,
        start: usize,
        count: Option<usize>,
    ) -> (usize, Vec<(usize, RowView)>) {
        let rows = self.order.iter().enumerate();
        let is_found =
            |(_, id): &(usize, &RowId)| self.script.rows().get(**id).is_some_and(&is_wanted);
        let found: Vec<_> = rows.filter(is_found).collect();
        let picked = found.iter().skip(start).take(count.unwrap_or(usize::MAX));
        let picked = picked.filter_map(|(index, id)| Some((*index, self.row(**id)?)));
        (found.len(), picked.collect())
    }

    /// By namespace.
    pub(crate) fn all_ext(&self, id: RowId) -> Reported<serde_json::Value> {
        let all = self.ext_of(id, self.script.namespaces())?.into_iter();
        let all = all.map(|(ns, value)| (ns.as_str().to_owned(), value));
        let all: std::collections::BTreeMap<_, _> = all.collect();
        serde_json::to_value(all).map_err(|error| std::io::Error::from(error).into())
    }

    pub fn search(&self, query: &str) -> Vec<Match> {
        self.find(MAX_MATCHES, |row| row.text.contains(query))
    }

    /// The sections, which divide the script.
    pub fn outline(&self) -> Vec<Match> {
        self.find(MAX_SECTIONS, |row| row.kind == Kind::Section)
    }

    fn find(&self, max: usize, is_wanted: impl Fn(&Row) -> bool) -> Vec<Match> {
        let rows = self.order.iter().enumerate();
        rows.filter_map(|(index, id)| Some((index, self.script.rows().get(*id)?)))
            .filter(|(_, row)| is_wanted(row))
            .take(max)
            .map(|(index, row)| Match {
                index,
                id: row.id,
                text: row.text.clone(),
            })
            .collect()
    }

    /// Changes every row that has `query`. Undo takes all of it back at once. Returns how many there were.
    pub fn replace(
        &mut self,
        author: &ClientId,
        query: &str,
        replacement: &str,
        base: Ver,
    ) -> Reported<usize> {
        let edits = self.replacing(query, replacement)?;
        let count = edits.len();
        if count > 0 {
            self.commit(author, edits, base)?;
        }
        Ok(count)
    }

    pub fn replacing(&self, query: &str, replacement: &str) -> Reported<Vec<Edit>> {
        if query.is_empty() {
            return Err(texts::nothing_to_search());
        }
        let mut bytes = 0_usize;
        let mut edits = Vec::new();
        for row in self.script.rows().iter() {
            let count = row.text.matches(query).count();
            if count == 0 {
                continue;
            }
            // A short query and a long replacement would fill the memory before the texts could be counted.
            let kept = row.text.len() - count * query.len();
            let added = count.saturating_mul(replacement.len());
            bytes = bytes.saturating_add(kept).saturating_add(added);
            if bytes > MAX_ADDED_BYTES {
                return Err(texts::too_much_to_add());
            }
            edits.push(Edit::Field(FieldEdit::SetText {
                id: row.id,
                text: row.text.replace(query, replacement).into(),
            }));
        }
        Ok(edits)
    }

    /// Puts suggestions into the script. Undo takes all of them back at once.
    pub fn accept(&mut self, author: &ClientId, chosen: &Chosen) -> Reported<()> {
        let edits = self.accepting(chosen)?;
        // A suggestion is only there while the text is the one that it was made for.
        self.commit(author, edits, Ver::MAX)
    }

    pub fn accepting(&mut self, chosen: &Chosen) -> Reported<Vec<Edit>> {
        let texts = self.notes.accept(chosen)?.into_iter();
        let edits = texts.map(|(id, text)| Edit::Field(FieldEdit::SetText { id, text }));
        let edits: Vec<_> = edits.collect();
        if added_bytes(&edits) > MAX_ADDED_BYTES {
            return Err(texts::too_much_to_add());
        }
        Ok(edits)
    }

    pub fn dismiss(&mut self, chosen: &Chosen) -> Reported<()> {
        self.notes.dismiss(chosen)
    }

    /// Leaves out what is about a text that a row does not have anymore.
    pub fn write_notes(&mut self, plugin: &PluginId, found: Vec<RowNotes>) -> Reported<()> {
        for notes in found {
            let row = notes.row;
            let current = self.script.rows().get(row).map(|row| &row.text);
            if current == Some(&notes.text) {
                self.notes.write(plugin, notes)?;
                self.follow(row);
            }
        }
        Ok(())
    }

    pub(crate) fn order(&self) -> Arc<Vec<RowId>> {
        self.order.clone()
    }

    pub(crate) fn list(&self, query: &NotesQuery) -> Listing {
        self.notes.list(&query.filter, self.order())
    }

    pub(crate) fn fill(&self, page: &mut NotesPage, places: Vec<(usize, RowId, u64)>) {
        let listed = places.into_iter().filter_map(|(index, row, id)| {
            let note = self.notes.of(row).iter().find(|note| note.id == id)?;
            Some(ListedNote {
                index,
                row,
                text: self.script.rows().get(row)?.text.clone(),
                note: note.clone(),
            })
        });
        page.notes = listed.collect();
    }

    fn follow(&mut self, id: RowId) {
        let row = self.script.rows().get(id);
        self.notes.follow(id, row.map(|row| &*row.text));
    }

    pub fn insert(
        &mut self,
        author: &ClientId,
        after: Option<RowId>,
        kind: Kind,
        text: &str,
    ) -> Reported<RowId> {
        self.insert_all(author, after, kind, vec![text.into()])
    }

    /// `RowId::SCRIPT` puts them before the first row.
    /// Undo takes all of the rows back at once. Returns the last of them.
    pub fn insert_all(
        &mut self,
        author: &ClientId,
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
    ) -> Reported<RowId> {
        self.insert_like(author, after, kind, texts, None, &[])
    }

    /// The same for rows that take over what the row `like` has in `namespaces`.
    pub fn insert_like(
        &mut self,
        author: &ClientId,
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
        like: Option<RowId>,
        namespaces: &[Namespace],
    ) -> Reported<RowId> {
        let count = texts.len() as u64;
        if count == 0 {
            return Err(texts::nothing_to_insert());
        }
        let insertion = self.insertion(after, kind, texts, like, namespaces)?;
        // An insertion never conflicts, so what the author has seen does not matter.
        let commit = self.edit(author, vec![insertion], 0)?;
        Ok(last_of(commit.first_id, count))
    }

    pub fn delete(&mut self, author: &ClientId, id: RowId, base: Ver) -> Reported<()> {
        self.edit(author, vec![Edit::Delete { id }], base).map(drop)
    }

    pub fn set_text(
        &mut self,
        author: &ClientId,
        id: RowId,
        text: &str,
        base: Ver,
    ) -> Reported<()> {
        let text = text.into();
        self.set_fields(author, vec![FieldEdit::SetText { id, text }], base)
    }

    /// Undo takes all of `edits` back at once.
    pub fn set_fields(
        &mut self,
        author: &ClientId,
        edits: Vec<FieldEdit>,
        base: Ver,
    ) -> Reported<()> {
        let edits = edits.into_iter().map(Edit::Field).collect();
        self.commit(author, edits, base)
    }

    /// Undo takes all of `edits` back at once. Rows without a place go to the end.
    pub fn commit(&mut self, author: &ClientId, edits: Vec<Edit>, base: Ver) -> Reported<()> {
        self.edit(author, edits, base).map(drop)
    }

    pub fn undo(&mut self, author: &ClientId) -> Result<()> {
        let commit = self.script.undo(author)?;
        commit.iter().for_each(|commit| self.reindex(commit));
        Ok(())
    }

    pub fn redo(&mut self, author: &ClientId) -> Result<()> {
        let commit = self.script.redo(author)?;
        commit.iter().for_each(|commit| self.reindex(commit));
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        let flushed = self.script.flush();
        self.absorb();
        flushed
    }

    /// Merges what something else has written. A damaged file may be half written until `gives_up`.
    /// Returns whether anything differs for those who see the script.
    pub(crate) fn take_in(&mut self, gives_up: bool) -> Result<bool> {
        let taken = self.script.take_in(gives_up);
        let is_changed = self.absorb();
        taken.map(|()| is_changed)
    }

    /// Lets the files have everything soon. `Session::write_step` does it.
    pub(crate) fn begin_write_back(&mut self) -> bool {
        self.script.is_unwritten() && self.script.begin_write_back()
    }

    pub(crate) fn write_step(&mut self) -> Result<bool> {
        self.script.step()
    }

    /// The script has done it already.
    fn absorb(&mut self) -> bool {
        self.load_all();
        let outside = self.script.take_outside();
        let is_changed = !outside.commits.is_empty() || !outside.troubles.is_empty();
        self.reindex_all(&outside.commits);
        for trouble in outside.troubles {
            let now = millis(SystemTime::now()).unwrap_or(0);
            let next = self.notices.last().map_or(0, |last| last.number + 1);
            self.notices.push(Notice {
                number: now.max(next),
                text: tell(trouble),
            });
        }
        let old = self.notices.len().saturating_sub(MAX_NOTICES);
        self.notices.drain(..old);
        is_changed
    }

    /// Handles a request that may arrive more than once. Rows without a place go to the end.
    pub fn receive(&mut self, client: &ClientId, mut request: Request) -> Result<Handled> {
        if let Body::Edit(edits) = &mut request.body {
            self.place(edits);
        }
        let handled = self.script.receive(client, request)?;
        if let Handled::Committed(commit) = &handled {
            self.reindex(commit);
        }
        Ok(handled)
    }

    fn place(&self, edits: &mut [Edit]) {
        for edit in edits {
            if let Edit::Insert { after, .. } | Edit::Move { after, .. } = edit {
                *after = match *after {
                    // What follows the script itself is its first row.
                    Some(RowId::SCRIPT) => None,
                    None => self.order.last().copied(),
                    after => after,
                };
            }
        }
    }

    /// New rows, which take over what the row `like` has in `namespaces`.
    pub fn insertion(
        &self,
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
        like: Option<RowId>,
        namespaces: &[Namespace],
    ) -> Reported<Edit> {
        let ext = match like {
            Some(like) if kind == Kind::Line => self.ext_of(like, namespaces.iter())?,
            _ => Vec::new(),
        };
        if bytes_of(&ext).saturating_mul(texts.len()) > MAX_ADDED_BYTES {
            return Err(texts::too_much_to_add());
        }
        let rows = texts.into_iter().map(|text| NewRow {
            kind,
            text,
            time: Time::default(),
            ext: ext.clone(),
        });
        let rows = rows.collect();
        Ok(Edit::Insert { after, rows })
    }

    /// Copies of `ids` in the order of the script, below the last of them.
    pub fn duplication(&self, ids: &[RowId]) -> Reported<Vec<Edit>> {
        let found = self.in_order(ids);
        if found.len() > MAX_COPIED_ROWS {
            return Err(texts::too_many_to_duplicate(MAX_COPIED_ROWS));
        }
        let mut bytes = 0;
        let mut rows = Vec::with_capacity(found.len());
        for row in &found {
            let ext = self.ext_of(row.id, self.script.namespaces())?;
            bytes += row.text.len() + bytes_of(&ext);
            if bytes > MAX_ADDED_BYTES {
                return Err(texts::too_much_to_add());
            }
            rows.push(NewRow {
                kind: row.kind,
                text: row.text.clone(),
                time: row.time,
                ext,
            });
        }
        let after = found.last().map(|row| row.id);
        Ok(vec![Edit::Insert { after, rows }])
    }

    /// Puts `ids` below `after` in the order of the script.
    pub fn moving(&self, ids: &[RowId], after: Option<RowId>) -> Reported<Vec<Edit>> {
        let ids: Vec<_> = self.in_order(ids).iter().map(|row| row.id).collect();
        if ids.len() > MAX_MOVED_ROWS {
            return Err(texts::too_many_to_move(MAX_MOVED_ROWS));
        }
        let moved: HashSet<_> = ids.iter().copied().collect();
        let mut after = after.or(self.order.last().copied());
        while let Some(own) = after.filter(|after| moved.contains(after)) {
            after = self.script.rows().previous(own);
        }
        let mut before = after.filter(|after| *after != RowId::SCRIPT);
        let is_in_place = ids.iter().all(|id| {
            let expected = before.replace(*id);
            self.script.rows().previous(*id) == expected
        });
        if is_in_place {
            return Err(texts::already_there());
        }
        let after = Some(after.unwrap_or(RowId::SCRIPT));
        Ok(vec![Edit::Move { ids, after }])
    }

    /// Puts the text of all lines into the first one, which then lasts until the end of the last.
    pub fn merging(&self, ids: &[RowId]) -> Reported<Vec<Edit>> {
        let found = self.in_order(ids);
        let [first, others @ ..] = found.as_slice() else {
            return Err(texts::nothing_to_merge());
        };
        if others.is_empty() || found.iter().any(|row| row.kind != Kind::Line) {
            return Err(texts::not_mergeable());
        }
        let mut text = String::new();
        for row in &found {
            let next = row.text.trim();
            let is_apart = |c: Option<char>| c.is_some_and(|c| c.is_ascii_graphic());
            // Languages without spaces stay as they are.
            if is_apart(text.chars().last()) && is_apart(next.chars().next()) {
                text.push(' ');
            }
            text.push_str(next);
        }
        let ends = found.iter().filter_map(|row| row.time.end_ms());
        let end = ends.max().max(first.time.start_ms());
        let end = end.filter(|_| found.iter().any(|row| row.time.end_ms().is_some()));
        let time = Time::new(first.time.start_ms(), end).map_err(|error| describe(&error))?;
        let id = first.id;
        let text = text.into();
        let mut edits = vec![Edit::Field(FieldEdit::SetText { id, text })];
        if time != first.time {
            edits.push(Edit::Field(FieldEdit::SetTime { id, time }));
        }
        edits.extend(others.iter().map(|row| Edit::Delete { id: row.id }));
        Ok(edits)
    }

    /// The texts of `ids` in the order of the script.
    pub fn texts(&self, ids: &[RowId]) -> Vec<Box<str>> {
        let found = self.in_order(ids).into_iter();
        found.map(|row| row.text.clone()).collect()
    }

    fn in_order(&self, ids: &[RowId]) -> Vec<&Row> {
        let wanted: HashSet<_> = ids.iter().collect();
        let rows = self.order.iter().filter(|id| wanted.contains(id));
        rows.filter_map(|id| self.script.rows().get(*id)).collect()
    }

    fn ext_of<'a>(
        &self,
        id: RowId,
        namespaces: impl Iterator<Item = &'a Namespace>,
    ) -> Reported<Vec<(Namespace, ExtValue)>> {
        let mut all = Vec::new();
        for ns in namespaces {
            let ext = self.script.ext(id, ns).map_err(|error| describe(&error))?;
            all.extend(ext.map(|ext| (ns.clone(), ext.value)));
        }
        Ok(all)
    }

    /// `base` is the version that `author` saw when starting to edit.
    fn edit(&mut self, author: &ClientId, mut edits: Vec<Edit>, base: Ver) -> Reported<Commit> {
        self.place(&mut edits);
        let commit = self.script.edit_since(author, edits, base);
        let commit = commit.map_err(|error| describe(&error))?;
        let commit = commit.ok_or_else(texts::conflict)?;
        self.reindex(&commit);
        Ok(commit)
    }

    /// The last version that changed a row, besides its time, or an ext in `ns`.
    pub(crate) fn changed_at(&self, ns: Option<&Namespace>) -> Ver {
        let in_ns = ns.and_then(|ns| self.changed_in.get(&Some(ns.clone())));
        let changed = [self.changed_in.get(&None), in_ns];
        let changed = changed.into_iter().flatten().copied();
        changed.fold(self.opened_at, Ver::max)
    }

    fn remember(&mut self, commit: &Commit) {
        for op in &commit.ops {
            if !matches!(op, Op::SetTime { .. }) {
                self.changed_in.insert(op.namespace().cloned(), commit.ver);
            }
            self.learn(op);
        }
    }

    /// The order can only be told after the last of them.
    fn reindex_all(&mut self, commits: &[Commit]) {
        let ops = || commits.iter().flat_map(|commit| &commit.ops);
        commits.iter().for_each(|commit| self.remember(commit));
        let is_ordering =
            |op: &Op| matches!(op, Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. });
        if ops().any(is_ordering) {
            self.order = Arc::new(self.script.rows().iter().map(|row| row.id).collect());
        }
    }

    fn learn(&mut self, op: &Op) {
        if let Op::SetText { id, .. }
        | Op::SetExt { id, .. }
        | Op::UnsetExt { id, .. }
        | Op::Delete { id } = op
        {
            self.touch(*id);
        }
        match op {
            Op::SetText { id, .. } | Op::Delete { id } => self.follow(*id),
            Op::Insert { row, .. } => self.follow(row.id),
            _ => {}
        }
    }

    fn reindex(&mut self, commit: &Commit) {
        self.remember(commit);
        let is_ordering =
            |op: &&Op| matches!(op, Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. });
        if commit.ops.iter().filter(is_ordering).count() > MAX_SEARCHED {
            let rows = self.script.rows().iter();
            self.order = Arc::new(rows.map(|row| row.id).collect());
            return;
        }
        if commit.ops.iter().any(|op| matches!(op, Op::Move { .. })) {
            return self.reindex_moved(commit);
        }
        let mut last = None;
        for op in &commit.ops {
            match op {
                Op::Insert { after, row } => {
                    // Many rows in a row, such as an import, are found without a search.
                    let at = last.filter(|at| self.order.get(*at).copied() == *after);
                    let at = at.or_else(|| after.and_then(|after| self.position(after)));
                    let at = at.map_or(0, |at| at + 1);
                    Arc::make_mut(&mut self.order).insert(at, row.id);
                    last = Some(at);
                }
                Op::Delete { id } => {
                    if let Some(at) = self.position(*id) {
                        Arc::make_mut(&mut self.order).remove(at);
                    }
                }
                Op::Move { .. }
                | Op::SetText { .. }
                | Op::SetTime { .. }
                | Op::SetExt { .. }
                | Op::UnsetExt { .. } => {}
            }
        }
    }

    /// Only what lies between the places that the rows left and reached is written.
    fn reindex_moved(&mut self, commit: &Commit) {
        let mut touched = HashSet::new();
        for op in &commit.ops {
            match op {
                Op::Move { id, after } => touched.extend([*id, after.unwrap_or(RowId::SCRIPT)]),
                Op::Insert { .. } | Op::Delete { .. } => {
                    let rows = self.script.rows().iter();
                    self.order = Arc::new(rows.map(|row| row.id).collect());
                    return;
                }
                _ => {}
            }
        }
        let is_touched = |id: &RowId| touched.contains(id);
        let is_from_start = touched.contains(&RowId::SCRIPT);
        let first = self.order.iter().position(is_touched).unwrap_or(0);
        let first = if is_from_start { 0 } else { first };
        let end = self
            .order
            .iter()
            .rposition(is_touched)
            .map_or(0, |at| at + 1);
        let rows = self.script.rows();
        let start = match first.checked_sub(1) {
            Some(before) => rows.next(self.order[before]),
            None => rows.first(),
        };
        let places = Arc::make_mut(&mut self.order)[first..end].iter_mut();
        places
            .zip(rows.iter_from(start))
            .for_each(|(place, row)| *place = row.id);
    }

    fn position(&self, id: RowId) -> Option<usize> {
        self.order.iter().rposition(|other| *other == id)
    }
}

fn tell(Trouble { file, kind, copy }: Trouble) -> Text {
    match (kind, copy) {
        (TroubleKind::Missing, _) => texts::deleted_outside(&file),
        (TroubleKind::Unreadable(reason), Some(copy)) => {
            texts::damaged_outside(&file, &reason, &copy)
        }
        (TroubleKind::Unreadable(reason), None) => texts::unreadable(&file, &reason),
        (TroubleKind::Outdated, copy) => texts::outdated_outside(&file, &copy.unwrap_or_default()),
        (TroubleKind::Conflict, copy) => texts::conflict_outside(&file, &copy.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn assert_indexed(session: &Session) {
        let rows: Vec<_> = session.script.rows().iter().map(|row| row.id).collect();
        assert_eq!(*session.order, rows);
    }

    fn texts(session: &Session) -> Vec<Box<str>> {
        let window = session.window(0, MAX_WINDOW);
        window.rows.into_iter().map(|row| row.text).collect()
    }

    #[test]
    fn index_follows_edits_undo_redo_and_reopen() {
        let dir = std::env::temp_dir().join(format!("viiiv-desktop-test-{}", std::process::id()));
        let mut session = Session::open(&dir).unwrap();
        let author = ClientId::from("desktop".to_owned());

        let first = session.insert(&author, None, Kind::Line, "a").unwrap();
        let last = session.insert(&author, None, Kind::Line, "c").unwrap();
        let after = Some(first);
        session.insert(&author, after, Kind::Line, "b").unwrap();
        assert_eq!(texts(&session), ["a", "b", "c"].map(Box::from));
        session.delete(&author, first, 3).unwrap();
        session.set_text(&author, last, "d", 3).unwrap();
        assert_indexed(&session);

        for _ in 0..5 {
            session.undo(&author).unwrap();
            assert_indexed(&session);
        }
        assert!(session.order.is_empty());
        for _ in 0..5 {
            session.redo(&author).unwrap();
            assert_indexed(&session);
        }
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));
        assert_eq!(session.search("d")[0].index, 1);
        assert!(session.delete(&author, first, 0).is_err());

        session.flush().unwrap();
        drop(session);
        let mut session = Session::open(&dir).unwrap();
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));

        let heading = session.insert(&author, None, Kind::Section, "e").unwrap();
        let more = ["bb", "f"].map(Box::from).to_vec();
        let added = session.insert_all(&author, Some(heading), Kind::Line, more);
        let added = added.unwrap();
        assert_indexed(&session);
        assert_eq!(session.row(added).unwrap().text, "f".into());
        let outline: Vec<_> = session.outline().iter().map(|m| (m.index, m.id)).collect();
        assert_eq!(outline, [(2, heading)]);
        assert_eq!(session.replace(&author, "b", "x", Ver::MAX), Ok(2));
        assert_eq!(texts(&session), ["x", "d", "e", "xx", "f"].map(Box::from));
        assert_eq!(session.replace(&author, "b", "x", Ver::MAX), Ok(0));
        assert!(session.replace(&author, "", "x", Ver::MAX).is_err());
        session.undo(&author).unwrap();
        let half = "x".repeat(MAX_ADDED_BYTES / 2);
        assert!(session.replacing("bb", &half).is_ok());
        assert_eq!(
            session.replacing("b", &half),
            Err(texts::too_much_to_add()),
            "the texts of all rows count together"
        );
        let rows = [added, heading].map(|id| Edit::Delete { id }).to_vec();
        session.commit(&author, rows, Ver::MAX).unwrap();
        assert_indexed(&session);
        assert_eq!(session.gone(&[added, last, heading]), [added, heading]);
        session.undo(&author).unwrap();
        assert_eq!(texts(&session), ["b", "d", "e", "bb", "f"].map(Box::from));
        session.undo(&author).unwrap();
        session.undo(&author).unwrap();
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moved_rows_keep_their_order_wherever_they_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        let author = ClientId::from("desktop".to_owned());
        let names = ["a", "b", "c", "d", "e"].map(Box::from).to_vec();
        session
            .insert_all(&author, None, Kind::Line, names)
            .unwrap();
        let all = session.order.clone();
        let mut put = |ids: &[usize], after: Option<RowId>, expected: &str| {
            let ids: Vec<_> = ids.iter().map(|index| all[*index]).collect();
            let edits = session.moving(&ids, after).unwrap();
            session.commit(&author, edits, Ver::MAX).unwrap();
            assert_indexed(&session);
            assert_eq!(texts(&session).concat(), expected);
            session.undo(&author).unwrap();
            assert_indexed(&session);
            session.redo(&author).unwrap();
            assert_indexed(&session);
            session.undo(&author).unwrap();
            assert_eq!(texts(&session).concat(), "abcde");
        };
        put(&[2], Some(RowId::SCRIPT), "cabde");
        put(&[0], Some(all[1]), "bacde");
        put(&[3, 1], Some(all[4]), "acebd");
        put(&[0, 4], None, "bcdae");
        put(&[1, 3], Some(all[3]), "acbde");
        put(&[0, 2], Some(all[0]), "acbde");
    }

    #[test]
    fn moving_in_50_000_rows_is_indexed_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        let author = ClientId::from("desktop".to_owned());
        let rows = vec![Box::from("line"); 50_000];
        session.insert_all(&author, None, Kind::Line, rows).unwrap();
        let moved = session.order[20_000..20_000 + MAX_MOVED_ROWS].to_vec();
        let edits = session.moving(&moved, Some(RowId::SCRIPT)).unwrap();
        session.commit(&author, edits, Ver::MAX).unwrap();
        assert_eq!(session.order[..MAX_MOVED_ROWS], moved);
        assert_indexed(&session);
        let edits = session.moving(&moved[..1], None).unwrap();
        session.commit(&author, edits, Ver::MAX).unwrap();
        assert_eq!(session.order.last(), moved.first());
        assert_indexed(&session);
        assert!(session.moving(&session.order, None).is_err());
        let last = session.order.last().copied().unwrap();
        assert!(
            session.moving(&[last], None).is_err(),
            "it is there already"
        );
    }

    #[test]
    fn rows_come_first_are_copied_and_are_merged() {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path()).unwrap();
        let author = ClientId::from("desktop".to_owned());
        let ns = Namespace::try_from("speaker".to_owned()).unwrap();

        let last = session.insert(&author, None, Kind::Line, "b c").unwrap();
        let start = Some(RowId::SCRIPT);
        let first = session.insert(&author, start, Kind::Line, "a").unwrap();
        assert_eq!(texts(&session), ["a", "b c"].map(Box::from));
        assert_indexed(&session);

        let value = ExtValue::parse("1".to_owned()).unwrap();
        let ns_of = |session: &Session, id| session.script.ext(id, &ns).unwrap();
        let (start, end) = (Some(1), Some(5));
        let edits = vec![
            FieldEdit::SetExt {
                id: first,
                ns: ns.clone(),
                value,
            },
            FieldEdit::SetTime {
                id: first,
                time: Time::new(start, None).unwrap(),
            },
            FieldEdit::SetTime {
                id: last,
                time: Time::new(Some(2), end).unwrap(),
            },
        ];
        session.set_fields(&author, edits, Ver::MAX).unwrap();
        let added = |session: &mut Session, namespaces: &[Namespace]| {
            let text = vec!["d".into()];
            let added =
                session.insert_like(&author, None, Kind::Line, text, Some(first), namespaces);
            added.unwrap()
        };
        let like = added(&mut session, std::slice::from_ref(&ns));
        assert!(ns_of(&session, like).is_some());
        session.undo(&author).unwrap();
        let unlike = added(&mut session, &[]);
        assert!(ns_of(&session, unlike).is_none());
        session.undo(&author).unwrap();

        let copies = session.duplication(&[last, first]).unwrap();
        session.commit(&author, copies, Ver::MAX).unwrap();
        assert_eq!(texts(&session), ["a", "b c", "a", "b c"].map(Box::from));
        assert!(ns_of(&session, session.order[2]).is_some());
        assert_indexed(&session);
        session.undo(&author).unwrap();

        assert_eq!(session.texts(&[last, first]), ["a", "b c"].map(Box::from));
        let value = format!("\"{}\"", "x".repeat(MAX_ADDED_BYTES / 2));
        let value = ExtValue::parse(value).unwrap();
        let id = last;
        let edit = FieldEdit::SetExt {
            id,
            ns: ns.clone(),
            value,
        };
        session.set_fields(&author, vec![edit], Ver::MAX).unwrap();
        assert!(session.duplication(&[last]).is_ok());
        let own = std::slice::from_ref(&ns);
        let like_last = |count| {
            let texts = vec!["".into(); count];
            session.insertion(None, Kind::Line, texts, Some(last), own)
        };
        assert!(like_last(1).is_ok());
        assert!(like_last(2).is_err(), "each row would copy the Ext");
        session.undo(&author).unwrap();
        let empty = vec!["".into(); MAX_COPIED_ROWS + 1];
        let added = session.insert_all(&author, None, Kind::Line, empty);
        let all = session.order.clone();
        assert!(session.duplication(&all).is_err());
        assert!(session.duplication(&all[..MAX_COPIED_ROWS]).is_ok());
        assert_eq!(added, Ok(*all.last().unwrap()));
        session.undo(&author).unwrap();

        assert!(session.merging(&[first]).is_err());
        let merged = session.merging(&[last, first]).unwrap();
        session.commit(&author, merged, Ver::MAX).unwrap();
        let row = session.row(first).unwrap();
        assert_eq!(
            (row.text, row.time),
            ("a b c".into(), Time::new(start, end).unwrap())
        );
        assert_eq!(*session.order, [first]);
        session.undo(&author).unwrap();
        assert_eq!(texts(&session), ["a", "b c"].map(Box::from));
    }
}
