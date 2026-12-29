use std::path::{Path, PathBuf};

use serde::Serialize;
use viiiv_core::{
    Body, ClientId, Commit, Durability, Edit, Error, FieldEdit, Handled, Kind, Namespace, NewRow,
    Op, Request, Result, RowId, Script, Time, Ver,
};

use crate::desk::Reported;

/// Shown to the person whose edit is refused.
pub(crate) const CONFLICT: &str = "another device changed this first";

/// Says what is wrong without a path of this PC, because devices see it too.
pub fn describe(error: &Error) -> String {
    match error {
        Error::Corrupt { path, reason } => {
            let name = path.file_name().unwrap_or_default();
            format!("{}: {reason}", name.display())
        }
        Error::InUse(_) => "this Script is in use by another process".to_owned(),
        error => error.to_string(),
    }
}

const MAX_WINDOW: usize = 1_000;
const MAX_MATCHES: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RowView {
    pub id: RowId,
    pub kind: Kind,
    pub text: Box<str>,
    #[serde(skip_serializing_if = "Time::is_unset")]
    pub time: Time,
}

#[derive(Default, Serialize)]
pub struct Window {
    pub ver: Ver,
    pub start: usize,
    pub total: usize,
    pub rows: Vec<RowView>,
}

#[derive(Serialize)]
pub struct Match {
    index: usize,
    id: RowId,
    text: Box<str>,
}

pub struct Session {
    dir: PathBuf,
    script: Script,
    order: Vec<RowId>,
}

impl Session {
    pub fn open(dir: &Path) -> Result<Self> {
        let script = if dir.join("script.jsonl").try_exists()? {
            Script::open(dir, Durability::PowerLoss)?
        } else {
            Script::create(dir, Durability::PowerLoss)?
        };
        Ok(Self {
            order: script.rows().iter().map(|row| row.id).collect(),
            script,
            dir: dir.canonicalize()?,
        })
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
        }
    }

    pub fn row(&self, id: RowId) -> Option<RowView> {
        let row = self.script.rows().get(id)?;
        Some(RowView {
            id,
            kind: row.kind,
            text: row.text.clone(),
            time: row.time,
        })
    }

    pub fn search(&self, query: &str) -> Vec<Match> {
        let rows = self.order.iter().enumerate();
        rows.filter_map(|(index, id)| Some((index, self.script.rows().get(*id)?)))
            .filter(|(_, row)| row.text.contains(query))
            .take(MAX_MATCHES)
            .map(|(index, row)| Match {
                index,
                id: row.id,
                text: row.text.clone(),
            })
            .collect()
    }

    pub fn insert(
        &mut self,
        author: &ClientId,
        after: Option<RowId>,
        kind: Kind,
        text: &str,
    ) -> Reported<RowId> {
        let row = NewRow {
            kind,
            text: text.into(),
            time: Time::default(),
            ext: Vec::new(),
        };
        let rows = vec![row];
        // An insertion never conflicts, so what the author has seen does not matter.
        let commit = self.edit(author, vec![Edit::Insert { after, rows }], 0)?;
        Ok(commit.first_id)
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
        self.script.flush()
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
            if let Edit::Insert { after, .. } = edit {
                *after = after.or_else(|| self.order.last().copied());
            }
        }
    }

    /// `base` is the version that `author` saw when starting to edit.
    fn edit(&mut self, author: &ClientId, mut edits: Vec<Edit>, base: Ver) -> Reported<Commit> {
        self.place(&mut edits);
        let commit = self.script.edit_since(author, edits, base);
        let commit = commit.map_err(|error| describe(&error))?;
        let commit = commit.ok_or(CONFLICT)?;
        self.reindex(&commit);
        Ok(commit)
    }

    fn reindex(&mut self, commit: &Commit) {
        let mut last = None;
        for op in &commit.ops {
            match op {
                Op::Insert { after, row } => {
                    // Many rows in a row, such as an import, are found without a search.
                    let at = last.filter(|at| self.order.get(*at).copied() == *after);
                    let at = at.or_else(|| after.and_then(|after| self.position(after)));
                    let at = at.map_or(0, |at| at + 1);
                    self.order.insert(at, row.id);
                    last = Some(at);
                }
                Op::Delete { id } => {
                    if let Some(at) = self.position(*id) {
                        self.order.remove(at);
                    }
                }
                Op::SetText { .. }
                | Op::SetTime { .. }
                | Op::SetExt { .. }
                | Op::UnsetExt { .. } => {}
            }
        }
    }

    fn position(&self, id: RowId) -> Option<usize> {
        self.order.iter().rposition(|other| *other == id)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn assert_indexed(session: &Session) {
        let rows: Vec<_> = session.script.rows().iter().map(|row| row.id).collect();
        assert_eq!(session.order, rows);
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
        let session = Session::open(&dir).unwrap();
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }
}
