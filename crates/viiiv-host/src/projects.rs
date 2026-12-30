use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use viiiv_core::{Kind, Namespace, Row, RowId, Script};
use viiiv_plugin_host::{is_portable_name, is_shown};

use crate::assets::millis;
use crate::desk::Reported;
use crate::private::save_private;
use crate::session::{Session, describe};

const LIST: &str = "projects.json";
const PROJECTS: &str = "projects";
const SCRIPTS: &str = "scripts";
const SCRIPT_FILE: &str = "script.jsonl";
const DEFAULT: &str = "default";
const DEFAULT_NAME: &str = "Default Project";

const MAX_NAME_CHARS: usize = 60;
const MAX_PROJECTS: usize = 1_000;
const MAX_SCRIPTS: usize = 1_000;
const MAX_PREVIEW_CHARS: usize = 200;
const MAX_SPEAKERS: usize = 100;
/// A cast that takes more is not worth the time to read it for a list.
const MAX_CAST_BYTES: u64 = 1 << 20;
/// No script can have such a name, so what is left of one is never shown.
const DELETED: &str = ".deleted-";
const NAME_TAKEN: &str = "there is a Script of this name already";

/// The app knows it by this, and asks whether to make one there.
const NOT_A_PROJECT: &str = "this folder is not a Project yet";

pub(crate) const NO_PROJECT: &str = "this Project does not exist";
/// Also the answer to a device that may not know that the script exists.
pub const NO_SCRIPT: &str = "this Script does not exist";

/// Names a folder that the Host has made or that a person has registered. It never holds a path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectId(Arc<str>);

impl ProjectId {
    fn random() -> io::Result<Self> {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        Ok(Self(format!("{:016x}", u64::from_be_bytes(bytes)).into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ProjectId {
    fn default() -> Self {
        Self(DEFAULT.into())
    }
}

impl TryFrom<String> for ProjectId {
    type Error = String;

    fn try_from(id: String) -> Result<Self, String> {
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if id.len() <= MAX_NAME_CHARS && id.chars().all(is_plain) && is_portable_name(&id) {
            Ok(Self(id.into()))
        } else {
            Err("not the ID of a Project".to_owned())
        }
    }
}

impl From<ProjectId> for String {
    fn from(id: ProjectId) -> Self {
        id.0.as_ref().to_owned()
    }
}

/// The name of one folder in `scripts/`, so it can never lead anywhere else.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ScriptId(Arc<str>);

impl ScriptId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ScriptId {
    fn default() -> Self {
        Self(DEFAULT.into())
    }
}

impl TryFrom<String> for ScriptId {
    type Error = String;

    fn try_from(id: String) -> Result<Self, String> {
        let is_name = is_portable_name(&id) && is_shown(&id, MAX_NAME_CHARS);
        if is_name && !id.starts_with(['.', ' ']) {
            Ok(Self(id.into()))
        } else {
            Err(format!(
                "a Script needs a name that can be a folder, of up to {MAX_NAME_CHARS} characters"
            ))
        }
    }
}

impl From<ScriptId> for String {
    fn from(id: ScriptId) -> Self {
        id.0.as_ref().to_owned()
    }
}

/// Names one script of this PC. The default is the one that is always there.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ScriptKey {
    #[serde(rename = "projectId")]
    pub project: ProjectId,
    #[serde(rename = "scriptId")]
    pub script: ScriptId,
}

impl ScriptKey {
    /// Tells the script apart from all others of this PC without naming its project.
    pub(crate) fn opaque_id(&self) -> String {
        // No ID of a project contains the separator.
        let key = format!("{}/{}", self.project.as_str(), self.script.as_str());
        URL_SAFE_NO_PAD.encode(Sha256::digest(key))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    pub id: ProjectId,
    pub name: String,
    /// Only for a folder that a person registered. No device may see it.
    pub path: Option<PathBuf>,
    pub scripts: Vec<ScriptId>,
    /// When a window of this PC showed it last, in milliseconds since 1970.
    pub opened_ms: Option<u64>,
    /// The folder is not there, such as on a drive that was taken out.
    pub is_missing: bool,
}

/// What a person sees of a script without opening it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptView {
    id: ScriptId,
    /// The first line that has a text.
    preview: Box<str>,
    lines: usize,
    /// When the last line ends. Nothing if no line has a time.
    length_ms: Option<u32>,
    edited_ms: Option<u64>,
    /// The names of those that the script itself has.
    speakers: Vec<Box<str>>,
    /// The first row that has the text that a person looks for.
    found: Option<Box<str>>,
}

/// What a plugin at `speaker-picker` keeps in the ext of the script, as far as the app knows it.
#[derive(Deserialize)]
struct Cast {
    speakers: Vec<Speaker>,
}

#[derive(Deserialize)]
struct Speaker {
    name: String,
}

impl Cast {
    fn names(self) -> impl Iterator<Item = Box<str>> {
        let names = self.speakers.into_iter().map(|speaker| speaker.name);
        names
            .take(MAX_SPEAKERS)
            .map(|name| name.chars().take(MAX_NAME_CHARS).collect())
    }

    /// The ext of the script is the first one in its file, since no row has a lower ID.
    fn in_folder(folder: &Path, namespace: &Namespace) -> Option<Self> {
        #[derive(Deserialize)]
        struct Line {
            id: RowId,
            value: Cast,
        }
        let path = folder.join(format!("{}.jsonl", namespace.as_str()));
        let mut lines = BufReader::new(fs::File::open(path).ok()?.take(MAX_CAST_BYTES)).lines();
        let line: Line = serde_json::from_str(&lines.nth(1)?.ok()?).ok()?;
        (line.id == RowId::SCRIPT).then_some(line.value)
    }

    fn in_script(script: &Script, namespace: &Namespace) -> Option<Self> {
        let ext = script.ext(RowId::SCRIPT, namespace).ok()??;
        serde_json::from_str(ext.value.as_json()).ok()
    }
}

impl ScriptView {
    pub(crate) fn is(&self, id: &ScriptId) -> bool {
        self.id == *id
    }

    /// Takes what `script` has instead of its files.
    pub(crate) fn review(&mut self, script: &Script, speakers: &[Namespace], query: &str) {
        let casts = speakers.iter().filter_map(|ns| Cast::in_script(script, ns));
        *self = Self::of(
            self.id.clone(),
            self.edited_ms,
            casts.flat_map(Cast::names).collect(),
            script.rows().iter().map(Cow::Borrowed),
            query,
        );
    }

    fn of<'a>(
        id: ScriptId,
        edited_ms: Option<u64>,
        speakers: Vec<Box<str>>,
        rows: impl Iterator<Item = Cow<'a, Row>>,
        query: &str,
    ) -> Self {
        let query = query.to_lowercase();
        let mut view = Self {
            id,
            preview: "".into(),
            lines: 0,
            length_ms: None,
            edited_ms,
            speakers,
            found: None,
        };
        for row in rows {
            if view.found.is_none() && !query.is_empty() && row.text.to_lowercase().contains(&query)
            {
                view.found = Some(shorten(&row.text));
            }
            if row.kind != Kind::Line {
                continue;
            }
            view.lines += 1;
            view.length_ms = view.length_ms.max(row.time.end_ms());
            if view.preview.is_empty() {
                view.preview = shorten(row.text.trim());
            }
        }
        view
    }
}

fn shorten(text: &str) -> Box<str> {
    text.chars().take(MAX_PREVIEW_CHARS).collect()
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: ProjectId,
    name: String,
    /// Nothing for a project in the folder of the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opened_ms: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct List {
    projects: Vec<Entry>,
}

/// The projects that this PC knows. The list is outside all of them.
pub(crate) struct Projects {
    dir: PathBuf,
    entries: Mutex<Vec<Entry>>,
}

impl Projects {
    /// `dir` is the folder for data of this app on this PC.
    pub(crate) fn open(dir: &Path) -> io::Result<Self> {
        let list = dir.join(LIST);
        let mut entries = match fs::read(&list) {
            Ok(json) => match serde_json::from_slice::<List>(&json) {
                Ok(List { projects }) => projects,
                Err(_) => {
                    warn!("damaged list of projects set aside");
                    fs::rename(&list, list.with_added_extension("damaged"))?;
                    Vec::new()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        let known = entries.len();
        let folder = dir.join(PROJECTS);
        fs::create_dir_all(folder.join(DEFAULT))?;
        // Finds again what a damaged list has lost.
        for id in folders(&folder)?.filter_map(|name| ProjectId::try_from(name).ok()) {
            if entries.iter().all(|entry| entry.id != id) {
                let is_default = id == ProjectId::default();
                let name = if is_default {
                    DEFAULT_NAME
                } else {
                    id.as_str()
                };
                let name = name.to_owned();
                entries.push(Entry {
                    id,
                    name,
                    path: None,
                    opened_ms: None,
                });
            }
        }
        entries.sort_by_key(|entry| entry.id != ProjectId::default());
        let projects = Self {
            dir: dir.to_owned(),
            entries: Mutex::new(entries),
        };
        if projects.entries().len() != known {
            projects.save(&projects.entries())?;
        }
        let entries = projects.entries().clone();
        let roots: Vec<_> = entries.iter().map(|it| projects.root_of(it)).collect();
        // Many files or a slow drive must not hold up the start.
        std::thread::spawn(move || roots.iter().for_each(|root| clear_deleted(root)));
        let root = folder.join(DEFAULT);
        if scripts_in(&root).is_empty() {
            make_script(&root, &ScriptId::default())?;
        }
        Ok(projects)
    }

    pub(crate) fn view(&self) -> Vec<ProjectView> {
        let entries = self.entries().clone();
        let view = |entry: Entry| ProjectView {
            scripts: scripts_in(&self.root_of(&entry)),
            is_missing: !self.root_of(&entry).is_dir(),
            opened_ms: entry.opened_ms,
            id: entry.id,
            name: entry.name,
            path: entry.path,
        };
        entries.into_iter().map(view).collect()
    }

    /// Makes a project in the folder of the app, with one script.
    pub(crate) fn create(&self, name: &str) -> Reported<ProjectId> {
        self.add(project_name(name)?, None, |root| {
            fs::create_dir(root)?;
            make_script(root, &ScriptId::default())
        })
    }

    /// Takes a folder of this PC as it is, or makes it a project if `can_make`.
    pub(crate) fn register(&self, path: &str, can_make: bool) -> Reported<ProjectId> {
        let path = self.folder(path)?;
        let known = |entry: &&Entry| entry.path.as_ref() == Some(&path);
        if let Some(entry) = self.entries().iter().find(known) {
            return Ok(entry.id.clone());
        }
        let is_new = scripts_of(&path).is_err();
        if is_new && !can_make {
            return Err(NOT_A_PROJECT.to_owned());
        }
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        let name = name.chars().take(MAX_NAME_CHARS).collect();
        self.add(name, Some(path), |root| {
            if is_new {
                make_script(root, &ScriptId::default())?;
            }
            Ok(())
        })
    }

    /// Tells where a registered folder has gone.
    pub(crate) fn relocate(&self, id: &ProjectId, path: &str) -> Reported<()> {
        let path = self.folder(path)?;
        scripts_of(&path).map_err(|_| NOT_A_PROJECT)?;
        let is_taken = |entry: &Entry| entry.id != *id && entry.path.as_ref() == Some(&path);
        if self.entries().iter().any(is_taken) {
            return Err("this folder is another Project already".to_owned());
        }
        self.update(id, |entry| {
            if entry.path.is_none() {
                return Err("only a registered folder can be somewhere else".to_owned());
            }
            entry.path = Some(path);
            Ok(())
        })
    }

    /// The folder of the project keeps its name.
    pub(crate) fn rename(&self, id: &ProjectId, name: &str) -> Reported<()> {
        let name = project_name(name)?;
        self.update(id, |entry| {
            entry.name = name;
            Ok(())
        })
    }

    /// Remembers that a window shows the project now.
    pub(crate) fn opened(&self, id: &ProjectId) -> Reported<()> {
        self.update(id, |entry| {
            entry.opened_ms = millis(SystemTime::now());
            Ok(())
        })
    }

    fn update(
        &self,
        id: &ProjectId,
        update: impl FnOnce(&mut Entry) -> Reported<()>,
    ) -> Reported<()> {
        let mut entries = self.entries();
        let mut changed = entries.clone();
        let found = changed.iter_mut().find(|entry| entry.id == *id);
        update(found.ok_or(NO_PROJECT)?)?;
        self.save(&changed).map_err(|error| error.to_string())?;
        *entries = changed;
        Ok(())
    }

    /// The scripts of a project as their files are. An edit that is only in the journal of one is missing.
    /// `speakers` are the namespaces that hold who speaks.
    pub(crate) fn scripts(
        &self,
        id: &ProjectId,
        speakers: &[Namespace],
        query: &str,
    ) -> Reported<Vec<ScriptView>> {
        let root = self.root(id)?;
        let folder = root.join(SCRIPTS);
        let view = |id: ScriptId| {
            let folder = folder.join(id.as_str());
            // A damaged file tells what is wrong once a person opens it.
            let file = fs::File::open(folder.join(SCRIPT_FILE)).ok();
            let edited = file.as_ref().and_then(|file| file.metadata().ok());
            let edited = edited.and_then(|file| file.modified().ok());
            let lines = file
                .into_iter()
                .flat_map(|file| BufReader::new(file).lines());
            // The first line is about the file itself.
            let rows = lines.skip(1).map_while(Result::ok);
            let rows = rows.filter_map(|line| serde_json::from_str(&line).ok());
            let casts = speakers
                .iter()
                .filter_map(|ns| Cast::in_folder(&folder, ns));
            let speakers = casts.flat_map(Cast::names).collect();
            let edited = edited.and_then(millis);
            ScriptView::of(id, edited, speakers, rows.map(Cow::Owned), query)
        };
        Ok(scripts_in(&root).into_iter().map(view).collect())
    }

    /// The full path of a folder that can be a project.
    fn folder(&self, path: &str) -> Reported<PathBuf> {
        let path = Path::new(path.trim());
        if !path.is_absolute() {
            return Err("a Project needs the full path of its folder".to_owned());
        }
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        if !path.is_dir() {
            return Err("this is not a folder".to_owned());
        }
        if path.join(SCRIPT_FILE).exists() {
            return Err("this is a Script. Choose the Project above `scripts`".to_owned());
        }
        // Otherwise a script or a plugin could get at the keys of this PC.
        let own = self.dir.canonicalize().map_err(|error| error.to_string())?;
        if path.starts_with(&own) || own.starts_with(&path) {
            return Err("this folder belongs to viiiv itself".to_owned());
        }
        Ok(path)
    }

    fn add(
        &self,
        name: String,
        path: Option<PathBuf>,
        prepare: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Reported<ProjectId> {
        let mut entries = self.entries();
        if entries.len() >= MAX_PROJECTS {
            return Err("there are too many Projects".to_owned());
        }
        let added = || {
            let id = ProjectId::random()?;
            let entry = Entry {
                id,
                name,
                path,
                opened_ms: None,
            };
            prepare(&self.root_of(&entry))?;
            let mut changed = entries.clone();
            changed.push(entry.clone());
            self.save(&changed)?;
            *entries = changed;
            info!(is_managed = entry.path.is_none(), "project added");
            Ok(entry.id)
        };
        added().map_err(|error: io::Error| error.to_string())
    }

    /// Forgets a registered folder and leaves its files alone.
    pub(crate) fn unregister(&self, id: &ProjectId) -> Reported<()> {
        let mut entries = self.entries();
        let found = entries.iter().find(|entry| entry.id == *id);
        if found.ok_or(NO_PROJECT)?.path.is_none() {
            return Err("only a registered folder can be taken off the list".to_owned());
        }
        let mut changed = entries.clone();
        changed.retain(|entry| entry.id != *id);
        self.save(&changed).map_err(|error| error.to_string())?;
        *entries = changed;
        info!("project unregistered");
        Ok(())
    }

    pub(crate) fn create_script(&self, key: &ScriptKey) -> Reported<()> {
        // Held to the end, so that the limit counts scripts that are made at the same time.
        let entries = self.entries();
        let entry = entries.iter().find(|entry| entry.id == key.project);
        let root = self.root_of(entry.ok_or(NO_PROJECT)?);
        if scripts_in(&root).len() >= MAX_SCRIPTS {
            return Err("there are too many Scripts in this Project".to_owned());
        }
        make_script(&root, &key.script).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => NAME_TAKEN.to_owned(),
            _ => error.to_string(),
        })?;
        info!("script created");
        Ok(())
    }

    /// Whether the script is there and nothing else has the name `to`.
    pub(crate) fn check_rename(&self, key: &ScriptKey, to: &ScriptId) -> Reported<()> {
        target_of(&self.find(key)?, key, to).map(drop)
    }

    /// Nobody may have the script open.
    pub(crate) fn rename_script(&self, key: &ScriptKey, to: &ScriptId) -> Reported<()> {
        let folder = self.find_unused(key)?;
        // Held so that nobody makes a script of the new name meanwhile.
        let _entries = self.entries();
        let target = target_of(&folder, key, to)?;
        fs::rename(&folder, &target).map_err(|error| error.to_string())?;
        info!("script renamed");
        Ok(())
    }

    /// Nobody may have the script open. All of its files are lost.
    pub(crate) fn delete_script(&self, key: &ScriptKey) -> Reported<()> {
        let folder = self.find_unused(key)?;
        let _entries = self.entries();
        // It goes as a whole, even if something ends the app before all files are gone.
        let id = ProjectId::random().map_err(|error| error.to_string())?;
        let doomed = folder.with_file_name(format!("{DELETED}{}", id.as_str()));
        fs::rename(&folder, &doomed).map_err(|error| error.to_string())?;
        info!("script deleted");
        // What is left goes at the next start. A script without some of its files must not come back.
        if fs::remove_dir_all(&doomed).is_err() {
            warn!("files of a deleted script left");
        }
        Ok(())
    }

    /// The folder of a script that no other process works on. A damaged one counts as unused.
    fn find_unused(&self, key: &ScriptKey) -> Reported<PathBuf> {
        let folder = self.find(key)?;
        match Session::open(&folder) {
            Err(error @ viiiv_core::Error::InUse(_)) => Err(describe(&error)),
            _ => Ok(folder),
        }
    }

    /// The folder of a script that is there.
    pub(crate) fn find(&self, key: &ScriptKey) -> Reported<PathBuf> {
        let entries = self.entries();
        let entry = entries.iter().find(|entry| entry.id == key.project);
        let root = self.root_of(entry.ok_or(NO_SCRIPT)?);
        drop(entries);
        let scripts = scripts_of(&root).map_err(|_| NO_SCRIPT)?;
        // A file system that ignores case would open one script under two names.
        let mut names = folders(&scripts).map_err(|_| NO_SCRIPT)?;
        let folder = scripts.join(key.script.as_str());
        let is_there = names.any(|name| name == key.script.as_str());
        if is_there && folder.join(SCRIPT_FILE).is_file() {
            Ok(folder)
        } else {
            Err(NO_SCRIPT.to_owned())
        }
    }

    /// The folder of a project. No device may see its path.
    pub(crate) fn root(&self, id: &ProjectId) -> Reported<PathBuf> {
        let entries = self.entries();
        let entry = entries.iter().find(|entry| entry.id == *id);
        Ok(self.root_of(entry.ok_or(NO_PROJECT)?))
    }

    fn root_of(&self, entry: &Entry) -> PathBuf {
        match &entry.path {
            Some(path) => path.clone(),
            None => self.dir.join(PROJECTS).join(entry.id.as_str()),
        }
    }

    fn save(&self, entries: &[Entry]) -> io::Result<()> {
        let projects = entries.to_vec();
        let json = serde_json::to_vec_pretty(&List { projects })?;
        save_private(&self.dir.join(LIST), &json)
    }

    fn entries(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn project_name(name: &str) -> Reported<String> {
    let name = name.trim();
    if name.is_empty() || !is_shown(name, MAX_NAME_CHARS) {
        return Err(format!(
            "a Project needs a name of up to {MAX_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_owned())
}

/// The names of the folders in `dir`. A link is none, since it can lead out of the project.
fn folders(dir: &Path) -> io::Result<impl Iterator<Item = String>> {
    let entries = fs::read_dir(dir)?.filter_map(Result::ok);
    let entries = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    Ok(entries.filter_map(|entry| entry.file_name().into_string().ok()))
}

/// Where the script goes under the name `to`.
fn target_of(folder: &Path, key: &ScriptKey, to: &ScriptId) -> Reported<PathBuf> {
    let target = folder.with_file_name(to.as_str());
    // A file system that ignores case finds the script itself under its new name.
    let full = |path: &Path| path.canonicalize().ok();
    let is_same = || full(&target) == full(folder);
    if key.script == *to || (target.symlink_metadata().is_ok() && !is_same()) {
        return Err(NAME_TAKEN.to_owned());
    }
    Ok(target)
}

/// Removes what is left of deleted scripts, and nothing else that a person may have put there.
fn clear_deleted(root: &Path) {
    let Ok(scripts) = scripts_of(root) else {
        return;
    };
    let is_id = |id: &str| id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    let is_doomed = |name: &String| name.strip_prefix(DELETED).is_some_and(is_id);
    for name in folders(&scripts).into_iter().flatten().filter(is_doomed) {
        if fs::remove_dir_all(scripts.join(name)).is_err() {
            warn!("files of a deleted script left");
        }
    }
}

fn scripts_of(root: &Path) -> io::Result<PathBuf> {
    let scripts = root.join(SCRIPTS);
    if scripts.symlink_metadata()?.is_dir() {
        Ok(scripts)
    } else {
        Err(io::ErrorKind::NotADirectory.into())
    }
}

fn scripts_in(root: &Path) -> Vec<ScriptId> {
    let Ok(scripts) = scripts_of(root) else {
        return Vec::new();
    };
    let names = folders(&scripts).into_iter().flatten();
    let is_script = |id: &ScriptId| scripts.join(id.as_str()).join(SCRIPT_FILE).is_file();
    let ids = names.filter_map(|name| ScriptId::try_from(name).ok());
    let mut ids: Vec<_> = ids.filter(is_script).collect();
    ids.sort();
    ids
}

fn make_script(root: &Path, id: &ScriptId) -> io::Result<()> {
    match fs::create_dir(root.join(SCRIPTS)) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let folder = scripts_of(root)?.join(id.as_str());
    let made = fs::create_dir(&folder);
    // A start that ended early may have left it empty.
    let is_empty = || fs::read_dir(&folder).is_ok_and(|mut files| files.next().is_none());
    let is_folder = || folder.symlink_metadata().is_ok_and(|found| found.is_dir());
    if made.is_err() && !(is_folder() && is_empty()) {
        return made;
    }
    Session::open(&folder)
        .map(drop)
        .map_err(|error| io::Error::other(describe(&error)))
}

/// The script that is always there. Its project is apart from what `dir` holds for this PC, such as keys.
pub fn default_script(dir: &Path) -> PathBuf {
    let path = [PROJECTS, DEFAULT, SCRIPTS, DEFAULT].map(OsStr::new);
    dir.join(path.iter().collect::<PathBuf>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(id: &str) -> ScriptId {
        id.to_owned().try_into().unwrap()
    }

    #[test]
    fn an_id_never_leads_anywhere_else() {
        for id in [
            "",
            ".",
            "..",
            "../a",
            "a/b",
            "a\\b",
            "/etc",
            "C:",
            "a:b",
            "a\0",
            ".git",
            " a",
            "a ",
            "a.",
            "nul",
            "COM1.txt",
            "a\u{202e}b",
            "a\nb",
        ] {
            assert!(ScriptId::try_from(id.to_owned()).is_err(), "{id:?}");
            assert!(ProjectId::try_from(id.to_owned()).is_err(), "{id:?}");
        }
        assert!(ScriptId::try_from("あ".repeat(MAX_NAME_CHARS + 1)).is_err());
        for id in ["default", "第1話", "ep 01 (draft)"] {
            assert_eq!(script(id).as_str(), id);
        }
        for id in ["A", "é", "a_b", &"a".repeat(99)] {
            assert!(ProjectId::try_from(id.to_owned()).is_err(), "{id:?}");
        }
        let key = serde_json::from_str::<ScriptKey>(r#"{"projectId":"default","scriptId":"../x"}"#);
        assert!(key.is_err());
    }

    #[test]
    fn an_old_default_project_is_registered_and_everything_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let old = default_script(dir.path());
        drop(Session::open(&old).unwrap());
        fs::create_dir_all(old.with_file_name("第2話")).unwrap();

        let projects = Projects::open(dir.path()).unwrap();
        let view = projects.view();
        assert_eq!(view.len(), 1);
        assert_eq!(view[0].id, ProjectId::default());
        assert_eq!(view[0].scripts, [ScriptId::default()], "an empty folder");
        assert_eq!(projects.find(&ScriptKey::default()).unwrap(), old);

        let id = projects.create(" 新しい作品 ").unwrap();
        let key = ScriptKey {
            project: id.clone(),
            script: script("第1話"),
        };
        projects.create_script(&key).unwrap();
        assert!(projects.create_script(&key).is_err(), "there already");
        let outside = tempfile::tempdir().unwrap();
        let external = projects
            .register(outside.path().to_str().unwrap(), true)
            .unwrap();
        let again = projects.register(outside.path().to_str().unwrap(), true);
        assert_eq!(again.unwrap(), external);
        for name in ["", "  ", "a\u{202e}b"] {
            assert!(projects.create(name).is_err(), "{name:?}");
        }

        let opened = Projects::open(dir.path()).unwrap();
        assert_eq!(opened.view(), projects.view());
        let names: Vec<_> = opened.view().into_iter().map(|view| view.name).collect();
        assert_eq!(names[..2], [DEFAULT_NAME, "新しい作品"]);
        assert_eq!(
            opened.view()[1].scripts,
            [script("default"), script("第1話")]
        );

        assert!(opened.unregister(&id).is_err(), "made by the app");
        opened.unregister(&external).unwrap();
        assert!(outside.path().is_dir());

        fs::write(dir.path().join(LIST), "{").unwrap();
        let damaged = Projects::open(dir.path()).unwrap();
        assert!(damaged.find(&key).is_ok());
        assert_eq!(damaged.view().len(), 2);
    }

    #[test]
    fn a_script_changes_its_name_or_goes_but_never_takes_the_place_of_another() {
        let dir = tempfile::tempdir().unwrap();
        let projects = Projects::open(dir.path()).unwrap();
        let named = |id: &str| ScriptKey {
            script: script(id),
            ..ScriptKey::default()
        };
        let names = || projects.view()[0].scripts.clone();
        projects.create_script(&named("a")).unwrap();
        for taken in ["a", "default"] {
            let refused = projects.rename_script(&named("a"), &script(taken));
            assert_eq!(refused, Err(NAME_TAKEN.to_owned()), "{taken}");
        }
        projects.rename_script(&named("a"), &script("A")).unwrap();
        assert_eq!(names(), [script("A"), script("default")]);
        let gone = projects.rename_script(&named("a"), &script("b"));
        assert_eq!(gone, Err(NO_SCRIPT.to_owned()));

        let folder = projects.find(&named("A")).unwrap();
        let used = Session::open(&folder).unwrap();
        assert!(projects.rename_script(&named("A"), &script("b")).is_err());
        assert!(projects.delete_script(&named("A")).is_err());
        drop(used);
        fs::write(folder.join(SCRIPT_FILE), "damaged").unwrap();
        projects.delete_script(&named("A")).unwrap();
        assert_eq!(names(), [ScriptId::default()]);
        let scripts = folder.parent().unwrap();
        assert_eq!(fs::read_dir(scripts).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_script_that_is_deleted_in_part_never_comes_back() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let projects = Projects::open(dir.path()).unwrap();
        let key = ScriptKey {
            script: script("a"),
            ..ScriptKey::default()
        };
        projects.create_script(&key).unwrap();
        let folder = projects.find(&key).unwrap();
        let scripts = folder.parent().unwrap();
        let locked = folder.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("file"), "").unwrap();
        let allow = |folder: &Path, mode| {
            fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(&locked, 0o500);
        assert_eq!(projects.delete_script(&key), Ok(()));
        assert!(projects.find(&key).is_err());
        projects.create_script(&key).unwrap();

        let left = || {
            let names = folders(scripts).unwrap();
            names.filter(|name| name.starts_with(DELETED)).count()
        };
        assert_eq!(left(), 1);
        let doomed = folders(scripts).unwrap();
        let mut doomed = doomed.filter(|name| name.starts_with(DELETED));
        allow(&scripts.join(doomed.next().unwrap()).join("locked"), 0o700);
        let own = scripts.join(format!("{DELETED}mine"));
        fs::create_dir(&own).unwrap();
        clear_deleted(&dir.path().join(PROJECTS).join(DEFAULT));
        assert_eq!(left(), 1);
        assert!(own.is_dir() && projects.find(&key).is_ok());
    }

    #[test]
    fn the_folder_of_the_app_and_a_script_are_no_project() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let projects = Projects::open(&app).unwrap();
        let script = default_script(&app);
        for path in [
            dir.path(),
            &app,
            &script,
            &app.join("missing"),
            Path::new("app"),
        ] {
            assert!(
                projects.register(path.to_str().unwrap(), true).is_err(),
                "{path:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_no_script() {
        use std::os::unix::fs::symlink;
        let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let secret = outside.path().join("scripts/secret");
        drop(Session::open(&secret).unwrap());
        let projects = Projects::open(dir.path()).unwrap();
        let key = |project: &ProjectId| ScriptKey {
            project: project.clone(),
            script: script("secret"),
        };
        let default = ProjectId::default();
        let link = default_script(dir.path()).with_file_name("secret");
        symlink(&secret, link).unwrap();
        assert!(projects.find(&key(&default)).is_err());
        assert_eq!(projects.view()[0].scripts.len(), 1);
        assert!(projects.create_script(&key(&default)).is_err());

        let other = tempfile::tempdir().unwrap();
        symlink(outside.path().join("scripts"), other.path().join("scripts")).unwrap();
        for can_make in [false, true] {
            let refused = projects.register(other.path().to_str().unwrap(), can_make);
            assert!(refused.is_err(), "{can_make}");
        }
    }

    #[test]
    fn a_folder_becomes_a_project_only_if_a_person_wants_it_and_is_found_again() {
        let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let projects = Projects::open(dir.path()).unwrap();
        let (old, new) = (outside.path().join("old"), outside.path().join("new"));
        fs::create_dir(&old).unwrap();
        let refused = projects.register(old.to_str().unwrap(), false);
        assert_eq!(refused, Err(NOT_A_PROJECT.to_owned()));
        assert!(!old.join(SCRIPTS).exists());
        let id = projects.register(old.to_str().unwrap(), true).unwrap();
        let find = |id: &ProjectId| {
            let mut all = projects.view().into_iter();
            all.find(|view| view.id == *id).unwrap()
        };
        assert_eq!(find(&id).scripts, [ScriptId::default()]);
        assert_eq!((find(&id).is_missing, find(&id).opened_ms), (false, None));
        projects.opened(&id).unwrap();
        assert!(find(&id).opened_ms.is_some());
        assert!(projects.rename(&id, " ").is_err());
        projects.rename(&id, " 第2期 ").unwrap();
        assert_eq!(find(&id).name, "第2期");
        assert!(old.is_dir());

        fs::rename(&old, &new).unwrap();
        assert!(find(&id).is_missing);
        let empty = outside.path().join("empty");
        fs::create_dir(&empty).unwrap();
        assert!(projects.relocate(&id, empty.to_str().unwrap()).is_err());
        projects.relocate(&id, new.to_str().unwrap()).unwrap();
        assert!(!find(&id).is_missing);
        let default = ProjectId::default();
        assert!(projects.relocate(&default, new.to_str().unwrap()).is_err());
    }
}
