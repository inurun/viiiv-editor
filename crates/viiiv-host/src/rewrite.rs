//! Changes a whole script into what one text says about it, in one commit or not at all.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use viiiv_core::{
    ClientId, Edit, Ext, ExtValue, FieldEdit, Kind, Namespace, NewRow, RowId, Time, Ver,
};
use viiiv_plugin_host::{PluginId, Surface, Text, UiKind};

use crate::desk::Reported;
use crate::matching::{match_rows, staying};
use crate::notation::{Item, LineError, Names, Refusal, check_size, normalized, parse, render};
use crate::permit::Permit;
use crate::seat::Seat;
use crate::session::{MAX_ADDED_BYTES, Session, describe};
use crate::texts;

const MAX_ATTEMPTS: usize = 3;
/// Of a preview, which a person looks through.
const MAX_DIFFERENCES: usize = 200;
const MAX_SHOWN_CHARS: usize = 200;

/// The slot of `speaker-picker` that adds speakers, and the start of those with their names.
/// See `wit/plugin.wit`.
pub(crate) const ADD_SPEAKERS: &str = "add";
const SPEAKER_NAME: &str = "name:";
/// Where the ext of a line has the ID of its speaker.
const SPEAKER: &str = "speaker";

pub(crate) struct Speaker {
    pub(crate) id: String,
    pub(crate) name: Text,
}

/// The plugin that keeps the speakers, and who they are.
type Kept = (PluginId, Vec<Speaker>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScriptText {
    /// The one to apply the changed text to.
    pub ver: Ver,
    /// Differs by language only in the names of speakers.
    pub text: Text,
}

/// One side of a row that differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Side {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<Text>,
    /// Its start.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Difference {
    pub kind: Kind,
    /// Where it is in the text, from 1. Nothing for a row that goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Nothing for a new row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<RowId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Side>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Side>,
    pub is_moved: bool,
}

/// How many rows a text changes. A moved one may also be among the changed ones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Plan {
    /// The script with the change, or before it if nothing was applied.
    pub ver: Ver,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub moved: usize,
    /// The first ones in the order of the text.
    pub differences: Vec<Difference>,
}

/// For a person who is still writing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preview {
    /// Nothing while something is wrong.
    pub plan: Option<Plan>,
    pub errors: Vec<LineError>,
}

struct Cast {
    ns: Namespace,
    speakers: Vec<Speaker>,
}

struct OldRow {
    id: RowId,
    kind: Kind,
    speaker: Option<String>,
    text: Box<str>,
}

/// Everything that a text is made from and compared with.
struct Snapshot {
    ver: Ver,
    /// When something that the text shows changed last.
    changed_at: Ver,
    cast: Option<Cast>,
    rows: Vec<OldRow>,
    ext: BTreeMap<RowId, Ext>,
}

#[derive(Deserialize)]
struct Assigned {
    speaker: String,
}

impl Snapshot {
    fn of(session: &Session, cast: Option<Cast>, changed_at: Ver) -> Reported<Self> {
        let script = session.script();
        let ns = cast.as_ref().map(|cast| &cast.ns);
        let ext = ns.map(|ns| script.all_ext(ns)).transpose();
        let ext = ext.map_err(|error| describe(&error))?.unwrap_or_default();
        let rows = script.rows().iter().map(|row| {
            let ext = ext.get(&row.id).filter(|_| row.kind == Kind::Line);
            let assigned = ext.map(|ext| serde_json::from_str(ext.value.as_json()));
            let assigned: Option<Assigned> = assigned.and_then(Result::ok);
            OldRow {
                id: row.id,
                kind: row.kind,
                speaker: assigned.map(|it| it.speaker),
                text: row.text.clone(),
            }
        });
        Ok(Self {
            ver: script.ver(),
            changed_at,
            rows: rows.collect(),
            cast,
            ext,
        })
    }

    fn names(&self) -> Names<'_> {
        let speakers = self.cast.iter().flat_map(|cast| &cast.speakers);
        let used = self.rows.iter().filter_map(|row| row.speaker.as_deref());
        Names::new(speakers.map(|it| (&*it.id, &it.name)), used)
    }

    fn items(&self) -> Vec<Item<'_>> {
        let items = self.rows.iter().map(|row| Item {
            kind: row.kind,
            speaker: row.speaker.as_deref(),
            text: normalized(&row.text),
        });
        items.collect()
    }

    /// The edits that make the script say what `text` does.
    fn rewrite(&self, text: &str) -> Result<(Plan, Vec<Edit>), Refusal> {
        let names = self.names();
        let written = parse(text, &names)?;
        let old = self.items();
        let new: Vec<_> = written.iter().map(|row| row.item.clone()).collect();
        let found = match_rows(&old, &new);

        let mut edits = Edits::default();
        let mut is_kept = vec![false; old.len()];
        for (new, at) in new.iter().zip(&found) {
            let Some(at) = *at else { continue };
            is_kept[at] = true;
            let id = self.rows[at].id;
            if new.text != old[at].text {
                let text = Box::from(&*new.text);
                edits.set(FieldEdit::SetText { id, text })?;
            }
            if new.speaker != old[at].speaker {
                edits.set(self.assign(id, new.speaker)?)?;
            }
        }
        for (row, _) in self.rows.iter().zip(&is_kept).filter(|(_, kept)| !**kept) {
            edits.push(Edit::Delete { id: row.id }, 0)?;
        }

        // First the rows that stay in the script take their order, and then the new ones go between them.
        let places: Vec<_> = found.iter().flatten().copied().collect();
        let stays = staying(&places);
        let mut last = RowId::SCRIPT;
        for (at, stays) in places.iter().zip(&stays) {
            let id = self.rows[*at].id;
            if !stays {
                edits.push(
                    Edit::Move {
                        ids: vec![id],
                        after: Some(last),
                    },
                    0,
                )?;
            }
            last = id;
        }
        let mut last = RowId::SCRIPT;
        let mut run = Vec::new();
        for (new, at) in new.iter().zip(&found) {
            if let Some(at) = *at {
                edits.insert(last, &mut run)?;
                last = self.rows[at].id;
                continue;
            }
            let ext = new
                .speaker
                .map(|speaker| self.with_speaker(None, Some(speaker)));
            let ext = ext.transpose()?.flatten();
            let bytes = ext.as_ref().map_or(0, |ext| ext.1.as_json().len());
            edits.count(new.text.len() + bytes)?;
            run.push(NewRow {
                kind: new.kind,
                text: Box::from(&*new.text),
                time: Time::default(),
                ext: ext.into_iter().collect(),
            });
        }
        edits.insert(last, &mut run)?;

        let mut is_moved = stays.iter().map(|stays| !stays);
        let is_moved: Vec<_> = found
            .iter()
            .map(|at| at.is_some() && is_moved.next() == Some(true))
            .collect();
        let lines = written.iter().map(|row| row.line);
        let mut plan = Plan {
            ver: self.ver,
            added: found.iter().filter(|at| at.is_none()).count(),
            removed: is_kept.iter().filter(|kept| !**kept).count(),
            moved: is_moved.iter().filter(|moved| **moved).count(),
            ..Plan::default()
        };
        let side = |item: &Item| Side {
            speaker: item.speaker.map(|id| names.name(id)),
            text: item.text.chars().take(MAX_SHOWN_CHARS).collect(),
        };
        let mut differences = Differences(&mut plan.differences);
        // Rows that go are told where they were, below the one that was in front of them.
        let tell_removed = |from: usize, differences: &mut Differences| {
            let gone = (from..old.len()).take_while(|at| !is_kept[*at]);
            for at in gone {
                differences.add(|| Difference {
                    kind: old[at].kind,
                    line: None,
                    row: Some(self.rows[at].id),
                    before: Some(side(&old[at])),
                    after: None,
                    is_moved: false,
                });
            }
        };
        tell_removed(0, &mut differences);
        let mut changed = 0;
        for (((new, at), line), is_moved) in new.iter().zip(&found).zip(lines).zip(is_moved) {
            let is_changed = at.is_some_and(|at| old[at] != *new);
            changed += usize::from(is_changed);
            if at.is_none() || is_changed || is_moved {
                differences.add(|| Difference {
                    kind: new.kind,
                    line: Some(line),
                    row: at.map(|at| self.rows[at].id),
                    before: at.map(|at| side(&old[at])),
                    after: Some(side(new)),
                    is_moved,
                });
            }
            if let Some(at) = at {
                tell_removed(at + 1, &mut differences);
            }
        }
        plan.changed = changed;
        Ok((plan, edits.all))
    }

    fn assign(&self, id: RowId, speaker: Option<&str>) -> Reported<FieldEdit> {
        let ext = self.with_speaker(self.ext.get(&id), speaker)?;
        if let Some((ns, value)) = ext {
            return Ok(FieldEdit::SetExt { id, ns, value });
        }
        let ns = self.cast.as_ref().map(|cast| cast.ns.clone());
        let ns = ns.ok_or_else(texts::no_plugin)?;
        Ok(FieldEdit::UnsetExt { id, ns })
    }

    /// Everything else that the plugin has written there stays as it is.
    fn with_speaker(
        &self,
        ext: Option<&Ext>,
        speaker: Option<&str>,
    ) -> Reported<Option<(Namespace, ExtValue)>> {
        let ns = self.cast.as_ref().map(|cast| cast.ns.clone());
        let ns = ns.ok_or_else(texts::no_plugin)?;
        let failed = |error: serde_json::Error| Text::from(std::io::Error::from(error));
        let fields = ext.and_then(|ext| serde_json::from_str(ext.value.as_json()).ok());
        let mut fields: BTreeMap<String, Box<RawValue>> = fields.unwrap_or_default();
        fields.remove(SPEAKER);
        if let Some(speaker) = speaker {
            let speaker = serde_json::value::to_raw_value(speaker).map_err(failed)?;
            fields.insert(SPEAKER.to_owned(), speaker);
        }
        if fields.is_empty() {
            return Ok(None);
        }
        let value = serde_json::to_string(&fields).and_then(ExtValue::parse);
        Ok(Some((ns, value.map_err(failed)?)))
    }
}

/// The first ones. The rest is only counted.
struct Differences<'a>(&'a mut Vec<Difference>);

impl Differences<'_> {
    fn add(&mut self, difference: impl FnOnce() -> Difference) {
        if self.0.len() < MAX_DIFFERENCES {
            self.0.push(difference());
        }
    }
}

/// Never holds more than one commit may.
#[derive(Default)]
struct Edits {
    all: Vec<Edit>,
    bytes: usize,
}

impl Edits {
    fn count(&mut self, bytes: usize) -> Reported<()> {
        self.bytes += bytes;
        if self.bytes > MAX_ADDED_BYTES {
            return Err(texts::too_much_to_change());
        }
        Ok(())
    }

    fn push(&mut self, edit: Edit, bytes: usize) -> Reported<()> {
        self.count(bytes)?;
        self.all.push(edit);
        Ok(())
    }

    fn set(&mut self, edit: FieldEdit) -> Reported<()> {
        let bytes = match &edit {
            FieldEdit::SetText { text, .. } => text.len(),
            FieldEdit::SetExt { value, .. } => value.as_json().len(),
            FieldEdit::SetTime { .. } | FieldEdit::UnsetExt { .. } => 0,
        };
        self.push(Edit::Field(edit), bytes)
    }

    /// The rows are counted already.
    fn insert(&mut self, after: RowId, run: &mut Vec<NewRow>) -> Reported<()> {
        if run.is_empty() {
            return Ok(());
        }
        let rows = std::mem::take(run);
        let after = Some(after);
        self.push(Edit::Insert { after, rows }, 0)
    }
}

impl Seat {
    /// Nothing if no plugin keeps any.
    pub(crate) fn speakers(&self) -> Reported<Option<Kept>> {
        Ok(self.speakers_at()?.1)
    }

    /// Also the version that the plugin was asked at.
    fn speakers_at(&self) -> Reported<(Ver, Option<Kept>)> {
        let panel = self.panel(Surface::SpeakerPicker)?;
        let panel = panel.ok_or_else(texts::no_plugin)?;
        for (plugin, tree) in panel.trees() {
            let is_adding = |kind: &UiKind| matches!(kind, UiKind::Button { action, .. } if action == ADD_SPEAKERS);
            if !tree.nodes().iter().any(|node| is_adding(&node.kind)) {
                continue;
            }
            let speakers = tree.nodes().iter().filter_map(|node| {
                let UiKind::TextField(field) = &node.kind else {
                    return None;
                };
                Some(Speaker {
                    id: field.slot.strip_prefix(SPEAKER_NAME)?.to_owned(),
                    name: field.value.clone(),
                })
            });
            return Ok((panel.ver, Some((plugin.clone(), speakers.collect()))));
        }
        // Without its speakers every line would look as if nobody spoke it.
        for (plugin, _) in self.desk().speaker_keepers()? {
            if let Some(error) = panel.error(&plugin) {
                return Err(error.clone());
            }
        }
        Ok((panel.ver, None))
    }

    /// No plugin is asked while the script is locked, so the speakers come first.
    fn snapshot(&self) -> Reported<Snapshot> {
        for _ in 0..MAX_ATTEMPTS {
            let (ver, found) = self.speakers_at()?;
            let keepers = self.desk().speaker_keepers()?;
            let cast = found.and_then(|(plugin, speakers)| {
                let keeper = keepers.into_iter().find(|(id, _)| *id == plugin);
                keeper.map(|(_, ns)| Cast { ns, speakers })
            });
            let snapshot = self.with(|session| {
                let changed_at = session.changed_at(cast.as_ref().map(|cast| &cast.ns));
                (changed_at <= ver).then(|| Snapshot::of(session, cast, changed_at))
            })?;
            if let Some(snapshot) = snapshot {
                return snapshot;
            }
        }
        Err(texts::script_kept_changing())
    }

    /// The whole script in the notation that the README describes.
    pub fn text(&self) -> Reported<ScriptText> {
        let snapshot = self.snapshot()?;
        let text = render(&snapshot.items(), &snapshot.names())?;
        let ver = snapshot.ver;
        Ok(ScriptText { ver, text })
    }

    fn rewrite(&self, text: &str, base: Ver) -> Result<(Snapshot, Plan, Vec<Edit>), Refusal> {
        check_size(text)?;
        let snapshot = self.snapshot()?;
        // The text would take back whatever else it does not know of.
        if snapshot.changed_at > base {
            return Err(texts::conflict().into());
        }
        let (plan, edits) = snapshot.rewrite(text)?;
        Ok((snapshot, plan, edits))
    }

    /// What `apply_text` would do.
    pub fn plan_text(&self, text: &str, base: Ver) -> Result<Plan, Refusal> {
        self.rewrite(text, base).map(|(_, plan, _)| plan)
    }

    pub fn preview_text(&self, text: &str, base: Ver) -> Reported<Preview> {
        match self.plan_text(text, base) {
            Ok(plan) => Ok(Preview {
                plan: Some(plan),
                errors: Vec::new(),
            }),
            Err(Refusal::Lines(errors)) => Ok(Preview { plan: None, errors }),
            Err(Refusal::Whole(reason)) => Err(reason),
        }
    }

    /// Changes the script into what `text` says. Rows that are still there keep their ID, their time and
    /// their ext. Undo takes all of it back at once.
    /// `base` is the version of the text that the person has changed. Nothing is applied if the script
    /// says anything else since, or if anything is wrong with `text`.
    pub fn apply_text(
        &self,
        author: &ClientId,
        text: &str,
        base: Ver,
        permit: &Permit,
    ) -> Result<Plan, Refusal> {
        for _ in 0..MAX_ATTEMPTS {
            // The script stays free for others while the rows are compared.
            let (snapshot, mut plan, edits) = self.rewrite(text, base)?;
            if edits.is_empty() {
                return Ok(plan);
            }
            let ns = snapshot.cast.as_ref().map(|cast| &cast.ns);
            let committed = self.with(|session| {
                if session.changed_at(ns) > snapshot.changed_at {
                    return None;
                }
                let commit = || session.commit(author, edits, Ver::MAX);
                let committed = permit.run(commit).flatten();
                Some(committed.map(|()| session.script().ver()))
            })?;
            if let Some(ver) = committed {
                plan.ver = ver?;
                self.changed(Some(author));
                return Ok(plan);
            }
        }
        Err(texts::script_kept_changing().into())
    }
}
