use std::path::{Path, PathBuf};

use serde::Serialize;
use viiiv_core::{
    ClientId, Commit, Durability, Edit, ExtValue, FieldEdit, Kind, Namespace, NewRow, Op, Result,
    RowId, Script,
};

const MAX_WINDOW: usize = 1_000;
const MAX_MATCHES: usize = 100;

#[derive(Serialize)]
pub(crate) struct RowView {
    id: RowId,
    kind: Kind,
    text: Box<str>,
    pitch: Option<ExtValue>,
    speed: Option<ExtValue>,
}

#[derive(Serialize)]
pub(crate) struct Window {
    start: usize,
    total: usize,
    rows: Vec<RowView>,
}

#[derive(Serialize)]
pub(crate) struct Match {
    index: usize,
    id: RowId,
    text: Box<str>,
}

pub(crate) struct Session {
    dir: PathBuf,
    script: Script,
    order: Vec<RowId>,
    pitch: Namespace,
    speed: Namespace,
    author: ClientId,
}

impl Session {
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let mut script = if dir.join("script.jsonl").try_exists()? {
            Script::open(dir, Durability::PowerLoss)?
        } else {
            Script::create(dir, Durability::PowerLoss)?
        };
        let pitch = Namespace::try_from("pitch".to_owned())?;
        let speed = Namespace::try_from("speed".to_owned())?;
        script.load(&pitch)?;
        script.load(&speed)?;
        Ok(Self {
            order: script.rows().iter().map(|row| row.id).collect(),
            script,
            pitch,
            speed,
            author: "desktop".to_owned().into(),
            dir: dir.canonicalize()?,
        })
    }

    pub(crate) fn switch(current: &mut Option<Self>, dir: &Path) -> Result<()> {
        let is_reopening = current
            .as_ref()
            .is_some_and(|session| dir.canonicalize().is_ok_and(|dir| dir == session.dir));
        if is_reopening {
            *current = None;
        }
        *current = Some(Self::open(dir)?);
        Ok(())
    }

    pub(crate) fn window(&self, start: usize, count: usize) -> Result<Window> {
        let total = self.order.len();
        let start = start.min(total);
        let ids = self.order[start..].iter().take(count.min(MAX_WINDOW));
        let rows = ids
            .filter_map(|id| self.row(*id).transpose())
            .collect::<Result<_>>()?;
        Ok(Window { start, total, rows })
    }

    pub(crate) fn row(&self, id: RowId) -> Result<Option<RowView>> {
        let Some(row) = self.script.rows().get(id) else {
            return Ok(None);
        };
        let ext = |ns| Ok::<_, viiiv_core::Error>(self.script.ext(id, ns)?.map(|ext| ext.value));
        Ok(Some(RowView {
            id,
            kind: row.kind,
            text: row.text.clone(),
            pitch: ext(&self.pitch)?,
            speed: ext(&self.speed)?,
        }))
    }

    pub(crate) fn search(&self, query: &str) -> Vec<Match> {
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

    pub(crate) fn insert(&mut self, after: Option<RowId>, kind: Kind, text: &str) -> Result<RowId> {
        let after = after.or_else(|| self.order.last().copied());
        let row = NewRow {
            kind,
            text: text.into(),
            ext: Vec::new(),
        };
        let commit = self.edit(Edit::Insert {
            after,
            rows: vec![row],
        })?;
        Ok(commit.first_id)
    }

    pub(crate) fn delete(&mut self, id: RowId) -> Result<()> {
        self.edit(Edit::Delete { id }).map(drop)
    }

    pub(crate) fn set_text(&mut self, id: RowId, text: &str) -> Result<()> {
        let text = text.into();
        self.edit(Edit::Field(FieldEdit::SetText { id, text }))
            .map(drop)
    }

    pub(crate) fn set_ext(&mut self, id: RowId, ns: Namespace, value: ExtValue) -> Result<()> {
        self.edit(Edit::Field(FieldEdit::SetExt { id, ns, value }))
            .map(drop)
    }

    pub(crate) fn unset_ext(&mut self, id: RowId, ns: Namespace) -> Result<()> {
        self.edit(Edit::Field(FieldEdit::UnsetExt { id, ns }))
            .map(drop)
    }

    pub(crate) fn undo(&mut self) -> Result<()> {
        let commit = self.script.undo(&self.author)?;
        commit.iter().for_each(|commit| self.reindex(commit));
        Ok(())
    }

    pub(crate) fn redo(&mut self) -> Result<()> {
        let commit = self.script.redo(&self.author)?;
        commit.iter().for_each(|commit| self.reindex(commit));
        Ok(())
    }

    pub(crate) fn flush(&mut self) -> Result<()> {
        self.script.flush()
    }

    fn edit(&mut self, edit: Edit) -> Result<Commit> {
        let commit = self.script.edit(&self.author, vec![edit])?;
        self.reindex(&commit);
        Ok(commit)
    }

    fn reindex(&mut self, commit: &Commit) {
        for op in &commit.ops {
            match op {
                Op::Insert { after, row } => {
                    let at = after.and_then(|after| self.position(after));
                    self.order.insert(at.map_or(0, |at| at + 1), row.id);
                }
                Op::Delete { id } => {
                    if let Some(at) = self.position(*id) {
                        self.order.remove(at);
                    }
                }
                Op::SetText { .. } | Op::SetExt { .. } | Op::UnsetExt { .. } => {}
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
        let window = session.window(0, MAX_WINDOW).unwrap();
        window.rows.into_iter().map(|row| row.text).collect()
    }

    #[test]
    fn a_failed_switch_keeps_the_open_script() {
        let root = std::env::temp_dir().join(format!("viiiv-switch-test-{}", std::process::id()));
        let mut current = None;
        Session::switch(&mut current, &root.join("a")).unwrap();
        fs::write(root.join("file"), "").unwrap();

        assert!(Session::switch(&mut current, &root.join("file")).is_err());
        let session = current.as_mut().unwrap();
        session.insert(None, Kind::Line, "a").unwrap();

        Session::switch(&mut current, &root.join("a")).unwrap();
        assert_eq!(texts(current.as_ref().unwrap()), [Box::from("a")]);
        drop(current);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn index_follows_edits_undo_redo_and_reopen() {
        let dir = std::env::temp_dir().join(format!("viiiv-desktop-test-{}", std::process::id()));
        let mut session = Session::open(&dir).unwrap();

        let first = session.insert(None, Kind::Line, "a").unwrap();
        let last = session.insert(None, Kind::Line, "c").unwrap();
        session.insert(Some(first), Kind::Line, "b").unwrap();
        assert_eq!(texts(&session), ["a", "b", "c"].map(Box::from));
        session.delete(first).unwrap();
        session.set_text(last, "d").unwrap();
        assert_indexed(&session);

        for _ in 0..5 {
            session.undo().unwrap();
            assert_indexed(&session);
        }
        assert!(session.order.is_empty());
        for _ in 0..5 {
            session.redo().unwrap();
            assert_indexed(&session);
        }
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));
        assert_eq!(session.search("d")[0].index, 1);
        assert!(session.delete(first).is_err());

        session.flush().unwrap();
        drop(session);
        let session = Session::open(&dir).unwrap();
        assert_eq!(texts(&session), ["b", "d"].map(Box::from));
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }
}
