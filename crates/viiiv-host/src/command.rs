use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use viiiv_core::{ClientId, Edit, ExtValue, FieldEdit, Kind, Namespace, RowId, Time, Ver};
use viiiv_plugin_host::{Event, PluginId, SlotValue, Surface, Text, UiKind, View};

use crate::desk::{Desk, Reported};
use crate::notation::{LineError, Refusal};
use crate::notes::{CheckState, Chosen, NoteFilter, NoteKind, NotesQuery};
use crate::permit::Permit;
use crate::projects::{ProjectId, ScriptId, ScriptKey};
use crate::rewrite::{ADD_SPEAKERS, Speaker};
use crate::seat::{ExportState, Seat, SlotsChange};
use crate::session::{RowView, Session, describe, last_of};
use crate::texts;

const SETTLE_INTERVAL: Duration = Duration::from_millis(50);
/// Of one page of notes, which holds no more.
const NOTES_PAGE: usize = 200;
/// The slot of `line-form` that says who speaks. See `wit/plugin.wit`.
const SPEAKER: &str = "speaker";

/// Everything that a program can ask for without a window.
/// What only a person may decide, such as what a plugin is allowed to do, is not among it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    Projects,
    CreateProject {
        name: String,
    },
    /// Adds a folder of this PC.
    AddProject {
        path: String,
        can_make: bool,
    },
    Scripts {
        project: String,
        query: String,
    },
    CreateScript {
        project: String,
        script: String,
    },
    Plugins,
    /// Something in one script.
    In {
        /// The ID of a project, or its name if no other has it.
        project: String,
        script: String,
        /// The version that whoever asks has seen. Nothing to change whatever is there now.
        #[serde(default)]
        base: Option<Ver>,
        work: Work,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Work {
    Rows {
        /// Nothing for all of them.
        rows: Vec<RowId>,
        query: String,
        only: Option<Kind>,
        /// Of those that fit the rest.
        start: usize,
        count: Option<usize>,
        has_ext: bool,
    },
    /// Without `after` they go to the end. `RowId::SCRIPT` puts them before the first row.
    Insert {
        after: Option<RowId>,
        kind: Kind,
        texts: Vec<Box<str>>,
        /// The row whose speaker they get.
        like: Option<RowId>,
    },
    SetText {
        row: RowId,
        text: Box<str>,
    },
    SetTime {
        row: RowId,
        start_ms: Option<u32>,
        end_ms: Option<u32>,
    },
    Delete {
        rows: Vec<RowId>,
    },
    Move {
        rows: Vec<RowId>,
        after: Option<RowId>,
    },
    Duplicate {
        rows: Vec<RowId>,
    },
    Merge {
        rows: Vec<RowId>,
    },
    Replace {
        query: String,
        replacement: String,
    },
    SetExt {
        row: RowId,
        ns: Namespace,
        value: ExtValue,
    },
    UnsetExt {
        row: RowId,
        ns: Namespace,
    },
    /// The whole script as one text.
    Text,
    /// Changes the script into what the text says, or nothing if anything is wrong with it.
    ApplyText {
        text: String,
        /// Only tells what would change.
        is_dry_run: bool,
    },
    Speakers,
    AddSpeakers {
        names: Vec<String>,
    },
    /// `speaker` is the ID of one, or its name if no other has it. Nothing for nobody.
    SetSpeaker {
        speaker: Option<String>,
        rows: Vec<RowId>,
    },
    Panel {
        view: View,
    },
    Act {
        plugin: PluginId,
        view: View,
        action: String,
    },
    SetSlot {
        plugin: PluginId,
        surface: Surface,
        rows: Vec<RowId>,
        slot: String,
        value: Value,
    },
    Check {
        plugin: Option<PluginId>,
        /// The button of the plugin that starts it. Nothing if there is only one.
        action: Option<String>,
        /// Puts all suggestions of the plugin into the script.
        accepts: bool,
    },
    Notes {
        kind: NoteKind,
    },
    Accept {
        row: RowId,
        note: u64,
    },
    Dismiss {
        row: RowId,
        note: u64,
    },
    Voices {
        makes: bool,
    },
    Export {
        plugin: Option<PluginId>,
        /// Nothing for the button `export`.
        action: Option<String>,
    },
}

/// What a program can tell apart. A person reads the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureKind {
    Failed,
    NotFound,
    /// Somebody else has changed it since.
    Conflict,
    /// Another process has the script or the data of the app.
    InUse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    pub reason: Text,
    /// What is wrong with which line of a text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<LineError>,
}

impl From<Text> for Failure {
    fn from(reason: Text) -> Self {
        let missing = [texts::no_project(), texts::no_script(), texts::no_row()];
        let kind = if missing.contains(&reason) {
            FailureKind::NotFound
        } else if reason == texts::conflict() {
            FailureKind::Conflict
        } else if reason == texts::script_in_use() || reason == texts::host_in_use() {
            FailureKind::InUse
        } else {
            FailureKind::Failed
        };
        Self {
            kind,
            reason,
            lines: Vec::new(),
        }
    }
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        let lines = match &refusal {
            Refusal::Whole(_) => Vec::new(),
            Refusal::Lines(lines) => lines.clone(),
        };
        Self {
            lines,
            ..Text::from(refusal).into()
        }
    }
}

type Answer = Result<Value, Failure>;

/// Waits for everything that the command starts.
pub(crate) fn run(desk: &Arc<Desk>, author: &ClientId, command: Command) -> Answer {
    Ok(match command {
        Command::Projects => to_value(desk.projects()?)?,
        Command::CreateProject { name } => json!({ "id": desk.create_project(&name)? }),
        Command::AddProject { path, can_make } => {
            json!({ "id": desk.register_project(&path, can_make)? })
        }
        Command::Scripts { project, query } => {
            let views = desk.script_views(&find_project(desk, &project)?, &query)?;
            to_value(views)?
        }
        Command::CreateScript { project, script } => {
            let project = find_project(desk, &project)?;
            to_value(desk.create_script(project, ScriptId::try_from(script)?)?)?
        }
        Command::Plugins => to_value(desk.plugins()?)?,
        Command::In {
            project,
            script,
            base,
            work,
        } => {
            let project = find_project(desk, &project)?;
            // A name that no script can have is not there either.
            let script = ScriptId::try_from(script).map_err(|_| texts::no_script())?;
            let seat = desk.seat(&ScriptKey { project, script })?;
            let base = base.unwrap_or(Ver::MAX);
            Worker { desk, seat, author }.run(base, work)?
        }
    })
}

fn find_project(desk: &Desk, wanted: &str) -> Reported<ProjectId> {
    let projects = desk.projects()?;
    if let Some(project) = projects.iter().find(|it| it.id.as_str() == wanted) {
        return Ok(project.id.clone());
    }
    let is_named = |name: &Text| match name {
        Text::Plain(name) => name == wanted,
        Text::Translated(names) => names.values().any(|name| name == wanted),
    };
    let mut named = projects.into_iter().filter(|it| is_named(&it.name));
    match (named.next(), named.next()) {
        (Some(project), None) => Ok(project.id),
        (Some(_), Some(_)) => Err(texts::several(wanted)),
        (None, _) => Err(texts::no_project()),
    }
}

fn to_value(value: impl Serialize) -> Reported<Value> {
    serde_json::to_value(value).map_err(|error| std::io::Error::from(error).into())
}

#[derive(Serialize)]
struct Listed {
    index: usize,
    #[serde(flatten)]
    row: RowView,
    #[serde(skip_serializing_if = "Option::is_none")]
    ext: Option<Value>,
}

struct Worker<'a> {
    desk: &'a Arc<Desk>,
    seat: Seat,
    author: &'a ClientId,
}

impl Worker<'_> {
    fn run(&self, base: Ver, work: Work) -> Answer {
        Ok(match work {
            Work::Rows {
                rows,
                query,
                only,
                start,
                count,
                has_ext,
            } => {
                self.expect(&rows)?;
                let is_wanted = |row: &viiiv_core::Row| {
                    (rows.is_empty() || rows.contains(&row.id))
                        && only.is_none_or(|kind| kind == row.kind)
                        && row.text.contains(&query)
                };
                self.seat
                    .with(|session| {
                        let (total, found) = session.pick(is_wanted, start, count);
                        let found = found.into_iter().map(|(index, row)| {
                            let ext = has_ext.then(|| session.all_ext(row.id)).transpose()?;
                            Ok(Listed { index, row, ext })
                        });
                        let found = found.collect::<Reported<Vec<_>>>()?;
                        let ver = session.script().ver();
                        Ok(json!({ "ver": ver, "total": total, "rows": to_value(found)? }))
                    })?
                    .map_err(|error: Text| error)?
            }
            Work::Insert {
                after,
                kind,
                texts,
                like,
            } => {
                self.expect(after.iter().filter(|row| **row != RowId::SCRIPT))?;
                self.expect(&like)?;
                let count = texts.len() as u64;
                let namespaces = self.seat.speaker_namespaces()?;
                let last = self.seat.edit(self.author, |session| {
                    session.insert_like(self.author, after, kind, texts, like, &namespaces)
                })?;
                let first = RowId(last.0 + 1 - count);
                debug_assert_eq!(last_of(first, count), last);
                let rows: Vec<_> = (first.0..=last.0).collect();
                json!({ "ver": self.ver()?, "rows": rows })
            }
            Work::SetText { row, text } => {
                self.set_fields(base, &[row], vec![FieldEdit::SetText { id: row, text }])?
            }
            Work::SetTime {
                row,
                start_ms,
                end_ms,
            } => {
                let time = Time::new(start_ms, end_ms).map_err(|error| describe(&error))?;
                self.set_fields(base, &[row], vec![FieldEdit::SetTime { id: row, time }])?
            }
            Work::SetExt { row, ns, value } => {
                let rows = Some(row).filter(|row| *row != RowId::SCRIPT);
                let edit = FieldEdit::SetExt { id: row, ns, value };
                self.set_fields(base, &rows, vec![edit])?
            }
            Work::UnsetExt { row, ns } => {
                let rows = Some(row).filter(|row| *row != RowId::SCRIPT);
                self.set_fields(base, &rows, vec![FieldEdit::UnsetExt { id: row, ns }])?
            }
            Work::Delete { rows } => {
                self.expect(&rows)?;
                let edits = rows.iter().map(|id| Edit::Delete { id: *id }).collect();
                self.commit(base, |_| Ok(edits))?
            }
            Work::Move { rows, after } => {
                self.expect(&rows)?;
                self.expect(after.iter().filter(|row| **row != RowId::SCRIPT))?;
                self.commit(base, |session| session.moving(&rows, after))?
            }
            Work::Duplicate { rows } => {
                self.expect(&rows)?;
                self.commit(base, |session| session.duplication(&rows))?
            }
            Work::Merge { rows } => {
                self.expect(&rows)?;
                self.commit(base, |session| session.merging(&rows))?
            }
            Work::Replace { query, replacement } => {
                let replace = |session: &mut Session| {
                    session.replace(self.author, &query, &replacement, base)
                };
                let count = self.seat.edit(self.author, replace)?;
                json!({ "ver": self.ver()?, "count": count })
            }
            Work::Text => to_value(self.seat.text()?)?,
            Work::ApplyText { text, is_dry_run } => {
                let plan = if is_dry_run {
                    self.seat.plan_text(&text, base)?
                } else {
                    let permit = &Permit::always();
                    self.seat.apply_text(self.author, &text, base, permit)?
                };
                to_value(plan)?
            }
            Work::Speakers => {
                let (plugin, speakers) = self.seat.speakers()?.ok_or_else(texts::no_plugin)?;
                let speakers = speakers.into_iter();
                let speakers = speakers.map(|it| json!({ "id": it.id, "name": it.name }));
                json!({ "plugin": plugin, "speakers": speakers.collect::<Vec<_>>() })
            }
            Work::AddSpeakers { names } => {
                let (plugin, _) = self.seat.speakers()?.ok_or_else(texts::no_plugin)?;
                let first = self.desk.next_number();
                let added = (first..).zip(names).map(|(number, name)| {
                    let id = format!(
                        "c{:x}{number:x}",
                        crate::assets::millis(std::time::SystemTime::now()).unwrap_or(0)
                    );
                    json!({ "id": id, "name": name }).to_string()
                });
                let value = SlotValue::Texts(added.collect());
                let view = Surface::SpeakerPicker.into();
                let slot = ADD_SPEAKERS.to_owned();
                self.send(
                    base,
                    &plugin,
                    view,
                    Event::SlotChanged { view, slot, value },
                )?;
                return self.run(base, Work::Speakers);
            }
            Work::SetSpeaker { speaker, rows } => {
                self.expect(&rows)?;
                let (plugin, speakers) = self.seat.speakers()?.ok_or_else(texts::no_plugin)?;
                let value = speaker.map(|wanted| find_speaker(&speakers, &wanted));
                let value = value.transpose()?;
                let value = value.map_or(SlotValue::Unset, |id| SlotValue::Texts(vec![id]));
                self.set_slots(base, &plugin, Surface::LineForm, rows, SPEAKER, value)?
            }
            Work::Panel { view } => {
                self.expect(&view.row)?;
                let panel = self.seat.panel(view)?;
                to_value(panel.ok_or_else(texts::no_row)?)?
            }
            Work::Act {
                plugin,
                view,
                action,
            } => {
                self.expect(&view.row)?;
                self.send(base, &plugin, view, Event::Action { view, action })?;
                self.outcome(&plugin, view)?
            }
            Work::SetSlot {
                plugin,
                surface,
                rows,
                slot,
                value,
            } => {
                self.expect(&rows)?;
                let value = serde_json::from_value(value).map_err(|_| texts::not_a_value())?;
                self.set_slots(base, &plugin, surface, rows, &slot, value)?
            }
            Work::Check {
                plugin,
                action,
                accepts,
            } => self.check(base, plugin, action, accepts)?,
            Work::Notes { kind } => {
                let (last, notes) = self.notes(kind)?;
                json!({ "last": last, "notes": notes })
            }
            Work::Accept { row, note } => {
                self.expect(&[row])?;
                let chosen = Chosen::One { row, id: note };
                self.accept(&chosen)?
            }
            Work::Dismiss { row, note } => {
                self.expect(&[row])?;
                let chosen = Chosen::One { row, id: note };
                self.seat
                    .edit(self.author, |session| session.dismiss(&chosen))?;
                json!({ "ver": self.ver()? })
            }
            Work::Voices { makes } => self.voices(makes)?,
            Work::Export { plugin, action } => self.export(base, plugin, action)?,
        })
    }

    fn ver(&self) -> Reported<Ver> {
        self.seat.with(|session| session.script().ver())
    }

    fn expect<'a>(&self, rows: impl IntoIterator<Item = &'a RowId>) -> Reported<()> {
        let rows: Vec<_> = rows.into_iter().copied().collect();
        let gone = self.seat.with(|session| session.gone(&rows))?;
        if gone.is_empty() {
            Ok(())
        } else {
            Err(texts::no_row())
        }
    }

    fn set_fields<'a>(
        &self,
        base: Ver,
        rows: impl IntoIterator<Item = &'a RowId>,
        edits: Vec<FieldEdit>,
    ) -> Reported<Value> {
        self.expect(rows)?;
        self.commit(base, |_| Ok(edits.into_iter().map(Edit::Field).collect()))
    }

    fn commit(
        &self,
        base: Ver,
        edits: impl FnOnce(&Session) -> Reported<Vec<Edit>>,
    ) -> Reported<Value> {
        let commit = |session: &mut Session| {
            let edits = edits(session)?;
            session.commit(self.author, edits, base)?;
            Ok::<_, Text>(json!({ "ver": session.script().ver() }))
        };
        self.seat.edit(self.author, commit)
    }

    fn set_slots(
        &self,
        base: Ver,
        plugin: &PluginId,
        surface: Surface,
        rows: Vec<RowId>,
        slot: &str,
        value: SlotValue,
    ) -> Reported<Value> {
        let slot = slot.to_owned();
        let view = View {
            surface,
            row: rows.first().copied(),
        };
        if rows.len() > 1 {
            let change = SlotsChange {
                surface,
                rows,
                slot,
                value,
            };
            let permit = Permit::always();
            self.seat
                .send_slots(self.author, base, plugin, change, permit)?;
            self.settle(plugin)?;
        } else {
            self.send(base, plugin, view, Event::SlotChanged { view, slot, value })?;
        }
        self.outcome(plugin, view)
    }

    fn send(&self, base: Ver, plugin: &PluginId, view: View, event: Event) -> Reported<()> {
        let permit = Permit::always();
        self.seat
            .send(self.author, base, plugin, view, event, permit)?;
        self.settle(plugin)
    }

    /// Waits for the jobs of the plugin, also for those of others at the script.
    fn settle(&self, plugin: &PluginId) -> Reported<()> {
        while self.seat.is_working(plugin)? {
            std::thread::sleep(SETTLE_INTERVAL);
        }
        Ok(())
    }

    /// What the plugin shows after it was asked for something, or why that failed.
    fn outcome(&self, plugin: &PluginId, view: View) -> Reported<Value> {
        let panel = self.seat.panel(view)?;
        let error = panel.as_ref().and_then(|panel| panel.error(plugin));
        if let Some(error) = error {
            return Err(error.clone());
        }
        let trees = panel.iter().flat_map(|panel| panel.trees());
        let tree = trees.into_iter().find(|(id, _)| *id == plugin);
        Ok(json!({ "ver": self.ver()?, "tree": tree.map(|(_, tree)| tree) }))
    }

    /// The only button at `surface` that fits.
    fn button(
        &self,
        surface: Surface,
        plugin: Option<PluginId>,
        action: Option<String>,
    ) -> Reported<(PluginId, String)> {
        let panel = self.seat.panel(surface)?.ok_or_else(texts::no_plugin)?;
        let mut found = Vec::new();
        for (id, tree) in panel.trees() {
            let buttons = tree.nodes().iter().filter_map(|node| match &node.kind {
                UiKind::Button { action, .. } => Some((id, action)),
                _ => None,
            });
            found.extend(buttons.filter(|(id, name)| {
                plugin.as_ref().is_none_or(|plugin| plugin == *id)
                    && action.as_ref().is_none_or(|action| action == *name)
            }));
        }
        match found.as_slice() {
            [] => {
                let error = plugin.and_then(|id| panel.error(&id).cloned());
                Err(error.unwrap_or_else(texts::no_plugin))
            }
            [(id, action)] => Ok(((*id).clone(), (*action).clone())),
            several => {
                let names = several.iter();
                let names = names.map(|(id, action)| format!("{} {action}", id.as_str()));
                Err(texts::which_action(&names.collect::<Vec<_>>().join(", ")))
            }
        }
    }

    fn check(
        &self,
        base: Ver,
        plugin: Option<PluginId>,
        action: Option<String>,
        accepts: bool,
    ) -> Reported<Value> {
        let view = View::from(Surface::ReviewPanel);
        let (plugin, action) = self.button(view.surface, plugin, action)?;
        self.send(base, &plugin, view, Event::Action { view, action })?;
        self.outcome(&plugin, view)?;
        let review = self.seat.with(|session| session.window(0, 0).review)?;
        let mut checks = review.checks.into_iter();
        let check = checks.find(|check| check.plugin == plugin);
        if let Some(check) = &check
            && check.state != CheckState::Done
        {
            let error = check.error.clone();
            return Err(error.unwrap_or_else(texts::check_stopped));
        }
        let (_, issues) = self.notes(NoteKind::Issue)?;
        let (last, suggestions) = self.notes(NoteKind::Suggestion)?;
        if accepts && !suggestions.is_empty() {
            let filter = NoteFilter {
                kind: NoteKind::Suggestion,
                category: None,
            };
            self.accept(&Chosen::All { filter, last })?;
        }
        Ok(json!({
            "ver": self.ver()?, "check": to_value(check)?, "issues": issues,
            "suggestions": suggestions, "accepted": accepts,
        }))
    }

    fn accept(&self, chosen: &Chosen) -> Reported<Value> {
        let accept = |session: &mut Session| session.accept(self.author, chosen);
        self.seat.edit(self.author, accept)?;
        Ok(json!({ "ver": self.ver()? }))
    }

    /// All of them, with the highest ID.
    fn notes(&self, kind: NoteKind) -> Reported<(u64, Vec<Value>)> {
        let (mut last, mut notes) = (0, Vec::new());
        loop {
            let filter = NoteFilter {
                kind,
                category: None,
            };
            let page = self.seat.notes(&NotesQuery {
                filter,
                start: notes.len(),
                count: NOTES_PAGE,
            })?;
            last = page.last.max(last);
            let is_last = page.notes.is_empty();
            for note in page.notes {
                notes.push(to_value(note)?);
            }
            if is_last || notes.len() >= page.total {
                return Ok((last, notes));
            }
        }
    }

    fn voices(&self, makes: bool) -> Reported<Value> {
        let mut view = self.seat.voices()?;
        // One action makes only so many, and those that fail stay missing.
        let mut left = usize::MAX;
        while makes && view.missing < left && view.missing > 0 {
            left = view.missing;
            self.seat.update_voices(self.author, Permit::always())?;
            loop {
                view = self.seat.voices()?;
                if view.making.is_none() {
                    break;
                }
                std::thread::sleep(SETTLE_INTERVAL);
            }
        }
        match view.failed {
            Some(failed) if makes => Err(failed.reason),
            _ => to_value(view),
        }
    }

    fn export(
        &self,
        base: Ver,
        plugin: Option<PluginId>,
        action: Option<String>,
    ) -> Reported<Value> {
        let view = View::from(Surface::ExportTarget);
        let action = action.or_else(|| Some("export".to_owned()));
        let (plugin, action) = self.button(view.surface, plugin, action)?;
        self.send(base, &plugin, view, Event::Action { view, action })?;
        self.outcome(&plugin, view)?;
        let export = self.seat.export_of(&plugin)?;
        let export = export.filter(|export| export.state == ExportState::Done);
        let export = export.ok_or_else(texts::nothing_exported)?;
        let folder = self.desk.project_folder(&self.seat.key().project)?;
        let file: PathBuf = folder.join("exports").join(&export.file);
        Ok(json!({ "plugin": plugin, "file": file, "rows": export.total }))
    }
}

fn find_speaker(speakers: &[Speaker], wanted: &str) -> Reported<String> {
    if speakers.iter().any(|speaker| speaker.id == wanted) {
        return Ok(wanted.to_owned());
    }
    let is_named = |name: &Text| match name {
        Text::Plain(name) => name == wanted,
        Text::Translated(names) => names.values().any(|name| name == wanted),
    };
    let mut named = speakers.iter().filter(|speaker| is_named(&speaker.name));
    match (named.next(), named.next()) {
        (Some(speaker), None) => Ok(speaker.id.clone()),
        (Some(_), Some(_)) => Err(texts::several(wanted)),
        (None, _) => Err(texts::no_speaker(wanted)),
    }
}
