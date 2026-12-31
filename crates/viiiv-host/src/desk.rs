use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use viiiv_core::Namespace;
use viiiv_plugin_host::{
    Address, CatalogKey, CloudCall, Manifest, OFFICIAL_CATALOG, OFFICIAL_CATALOG_KEY, PluginId,
    Settings, Surface, Text, WasmHash,
};

use crate::account::{Account, NoToken};
use crate::app::{App, AppView};
use crate::assets::{self, Assets};
use crate::people::Change;
use crate::projects::{ProjectId, ProjectView, Projects, ScriptId, ScriptKey, ScriptView};
use crate::seat::{Opened, Seat};
use crate::shelf::{PluginView, Shelf, ShortcutsView, StoreView};
use crate::texts;

/// Each open script holds all of its rows and an instance of every plugin that it uses.
pub const MAX_OPEN_SCRIPTS: usize = 8;
/// Long enough to come back from another script or a lost connection without loading again.
const IDLE_LIMIT: Duration = Duration::from_mins(5);

pub type Reported<T> = Result<T, Text>;

/// Everything that can be installed or updated.
#[derive(Serialize)]
pub struct Store {
    app: AppView,
    #[serde(flatten)]
    plugins: StoreView,
}

struct Entry {
    script: Arc<Opened>,
    /// How many seats there are.
    uses: usize,
    /// When the number of seats changed last.
    since: Instant,
}

#[derive(Default)]
struct Scripts {
    entries: HashMap<ScriptKey, Entry>,
    is_sweeping: bool,
}

/// The projects, the open scripts and the plugins of this PC.
/// A script stays open while anybody has a seat at it, and everybody there shares it.
pub struct Desk {
    dir: PathBuf,
    projects: OnceLock<Reported<Projects>>,
    /// Never locked by a thread that holds an open script.
    scripts: Mutex<Scripts>,
    idle_limit: Duration,
    numbers: AtomicU64,
    shelf: OnceLock<Reported<Shelf>>,
    catalog: String,
    catalog_key: String,
    app: App,
    account: OnceLock<Arc<Account>>,
    store_watchers: Watchers,
    project_watchers: Watchers,
}

#[derive(Default)]
pub(crate) struct Watchers(Mutex<HashMap<String, Watcher>>);

type Watcher = Box<dyn Fn() + Send>;

impl Watchers {
    pub(crate) fn add(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.lock().insert(name.to_owned(), Box::new(changed));
    }

    pub(crate) fn tell(&self) {
        self.lock().values().for_each(|changed| changed());
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Watcher>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Desk {
    /// `dir` is the folder for data of this app on this PC.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            projects: OnceLock::new(),
            scripts: Mutex::default(),
            idle_limit: IDLE_LIMIT,
            numbers: AtomicU64::default(),
            shelf: OnceLock::new(),
            catalog: OFFICIAL_CATALOG.to_owned(),
            catalog_key: OFFICIAL_CATALOG_KEY.to_owned(),
            app: App::default(),
            account: OnceLock::new(),
            store_watchers: Watchers::default(),
            project_watchers: Watchers::default(),
        }
    }

    /// Reads another catalog, for development and tests. It can make any plugin look official.
    /// It has to be signed too. Without a key it is never asked for.
    #[must_use]
    pub fn with_catalog(self, catalog: String, catalog_key: String) -> Self {
        Self {
            catalog,
            catalog_key,
            ..self
        }
    }

    #[must_use]
    pub fn with_app(self, app: App) -> Self {
        Self { app, ..self }
    }

    /// Closes a script that nobody uses after another time than usual.
    #[must_use]
    pub fn with_idle_limit(self, idle_limit: Duration) -> Self {
        Self { idle_limit, ..self }
    }

    /// Lets official plugins use the viiiv Cloud as the person who is signed in. Only the first account counts.
    pub fn use_account(&self, account: Arc<Account>) {
        let _ = self.account.set(account);
    }

    /// Fails with a code for clients and plugins, never with what the server says.
    pub(crate) fn call_cloud(&self, call: &CloudCall) -> Reported<String> {
        let account = self.account.get().ok_or(NoToken::SignedOut)?;
        let body = serde_json::from_str(call.body.as_json()).map_err(io::Error::from)?;
        let answer = account.call::<serde_json::Value>(&call.path, &body);
        Ok(answer.map(|answer| answer.to_string())?)
    }

    pub fn projects(&self) -> Reported<Vec<ProjectView>> {
        Ok(self.list()?.view())
    }

    /// Makes a project in the folder of the app.
    pub fn create_project(&self, name: &str) -> Reported<ProjectId> {
        let created = self.list()?.create(name)?;
        self.project_watchers.tell();
        Ok(created)
    }

    /// Adds a folder of this PC. No device may choose the path.
    pub fn register_project(&self, path: &str, can_make: bool) -> Reported<ProjectId> {
        let registered = self.list()?.register(path, can_make)?;
        self.project_watchers.tell();
        Ok(registered)
    }

    /// Finds a registered folder again that has moved. No device may choose the path.
    pub fn relocate_project(&self, id: &ProjectId, path: &str) -> Reported<()> {
        self.list()?.relocate(id, path)?;
        self.close_all_of(id);
        self.project_watchers.tell();
        Ok(())
    }

    pub fn rename_project(&self, id: &ProjectId, name: &str) -> Reported<()> {
        self.list()?.rename(id, name)?;
        self.project_watchers.tell();
        Ok(())
    }

    /// Remembers that a window of this PC shows the project.
    pub fn project_opened(&self, id: &ProjectId) -> Reported<()> {
        self.list()?.opened(id)?;
        self.project_watchers.tell();
        Ok(())
    }

    /// What the scripts of a project are about, and where `query` is in them.
    pub fn script_views(&self, id: &ProjectId, query: &str) -> Reported<Vec<ScriptView>> {
        let speakers = self.speaker_namespaces()?;
        let mut views = self.list()?.scripts(id, &speakers, query)?;
        // An open script knows more than its file does.
        for script in self.all_open() {
            let key = script.key();
            let is_it = |view: &&mut ScriptView| key.project == *id && *view.id() == key.script;
            if let Some(view) = views.iter_mut().find(is_it) {
                script.review(view, &speakers, query);
            }
        }
        Ok(views)
    }

    /// The sound, images and video that a person has put into the project.
    pub fn assets(&self, id: &ProjectId) -> Reported<Assets> {
        Ok(assets::list(&self.project_folder(id)?))
    }

    /// The file of one of them, small enough to show.
    pub fn asset(&self, id: &ProjectId, path: &str) -> Reported<PathBuf> {
        assets::find(&self.project_folder(id)?, path)
    }

    pub fn project_folder(&self, id: &ProjectId) -> Reported<PathBuf> {
        self.list()?.root(id)
    }

    /// Takes a registered folder off the list and closes its scripts. The files stay.
    pub fn unregister_project(&self, id: &ProjectId) -> Reported<()> {
        self.list()?.unregister(id)?;
        self.close_all_of(id);
        self.project_watchers.tell();
        Ok(())
    }

    fn close_all_of(&self, id: &ProjectId) {
        for script in self.all_open() {
            if script.key().project == *id {
                script.close();
                script.changed(&Change::Content { by: None });
            }
        }
    }

    pub fn create_script(&self, project: ProjectId, script: ScriptId) -> Reported<ScriptKey> {
        let key = ScriptKey { project, script };
        self.list()?.create_script(&key)?;
        self.project_watchers.tell();
        Ok(key)
    }

    /// Whether `rename_script` would find the script and a free name now.
    pub fn check_rename(&self, key: &ScriptKey, to: &ScriptId) -> Reported<()> {
        self.list()?.check_rename(key, to)
    }

    /// Whoever has the script open sees it closed. What names it elsewhere, such as a grant, is not changed.
    pub fn rename_script(self: &Arc<Self>, key: &ScriptKey, to: ScriptId) -> Reported<ScriptKey> {
        self.away(key, |list| list.rename_script(key, &to))?;
        Ok(ScriptKey {
            project: key.project.clone(),
            script: to,
        })
    }

    /// The same for good.
    pub fn delete_script(self: &Arc<Self>, key: &ScriptKey) -> Reported<()> {
        self.away(key, |list| list.delete_script(key))
    }

    fn away(
        self: &Arc<Self>,
        key: &ScriptKey,
        change: impl FnOnce(&Projects) -> Reported<()>,
    ) -> Reported<()> {
        let list = self.list()?;
        list.find(key)?;
        let script = self.reserve(key)?;
        let changed = script.away(|| change(list));
        self.leave(key);
        script.changed(&Change::Content { by: None });
        self.project_watchers.tell();
        changed
    }

    /// `changed` runs whenever the projects or their scripts may have changed. It must not wait for the desk.
    /// A later watcher of the same name replaces this one.
    pub fn watch_projects(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.project_watchers.add(name, changed);
    }

    /// Opens the script, or shares it if it is open.
    pub fn seat(self: &Arc<Self>, key: &ScriptKey) -> Reported<Seat> {
        // A script that does not exist must not push out another.
        self.list()?.find(key)?;
        let seat = Seat::new(self.clone(), self.reserve(key)?);
        seat.with(|_| ())?;
        Ok(seat)
    }

    /// Counts one more seat, and closes a script that nobody uses if there is no room.
    fn reserve(&self, key: &ScriptKey) -> Reported<Arc<Opened>> {
        loop {
            let mut scripts = self.scripts();
            let entries = &mut scripts.entries;
            if let Some(entry) = entries.get_mut(key) {
                entry.uses += 1;
                return Ok(entry.script.clone());
            }
            if entries.len() < MAX_OPEN_SCRIPTS {
                let script = Arc::new(Opened::new(key.clone()));
                let entry = Entry {
                    script: script.clone(),
                    uses: 1,
                    since: Instant::now(),
                };
                entries.insert(key.clone(), entry);
                return Ok(script);
            }
            let unused = entries.iter().filter(|(_, entry)| entry.uses == 0);
            let oldest = unused.min_by_key(|(_, entry)| entry.since);
            let oldest = oldest.map(|(key, _)| key.clone());
            drop(scripts);
            self.unload(&oldest.ok_or_else(texts::too_many_scripts)?);
        }
    }

    pub(crate) fn leave(self: &Arc<Self>, key: &ScriptKey) {
        let mut scripts = self.scripts();
        let Some(entry) = scripts.entries.get_mut(key) else {
            return;
        };
        entry.uses -= 1;
        entry.since = Instant::now();
        if entry.uses > 0 {
            return;
        }
        if !entry.script.is_loaded() {
            scripts.entries.remove(key);
        } else if !scripts.is_sweeping {
            scripts.is_sweeping = true;
            let (desk, wait) = (Arc::downgrade(self), self.idle_limit);
            std::thread::spawn(move || sweep(&desk, wait));
        }
    }

    /// Closes what nobody has used for too long, and returns how long to wait for the next.
    fn sweep(&self) -> Option<Duration> {
        loop {
            let mut scripts = self.scripts();
            let unused = scripts.entries.iter().filter(|(_, entry)| entry.uses == 0);
            let Some((key, entry)) = unused.min_by_key(|(_, entry)| entry.since) else {
                scripts.is_sweeping = false;
                return None;
            };
            let wait = self.idle_limit.saturating_sub(entry.since.elapsed());
            if !wait.is_zero() {
                return Some(wait);
            }
            let key = key.clone();
            drop(scripts);
            self.unload(&key);
        }
    }

    /// Closes the script unless somebody took a seat meanwhile.
    fn unload(&self, key: &ScriptKey) {
        let find = |scripts: &Scripts| {
            let entry = scripts.entries.get(key)?;
            (entry.uses == 0).then(|| entry.script.clone())
        };
        let Some(script) = find(&self.scripts()) else {
            return;
        };
        // Whoever takes a seat now waits for this and loads the script again.
        script.close();
        let mut scripts = self.scripts();
        if find(&scripts).is_some_and(|script| !script.is_loaded()) {
            scripts.entries.remove(key);
        }
    }

    fn all_open(&self) -> Vec<Arc<Opened>> {
        let scripts = self.scripts();
        let entries = scripts.entries.values();
        entries.map(|entry| entry.script.clone()).collect()
    }

    /// Closes every script, with all edits in its files.
    pub fn close(&self) {
        self.all_open().iter().for_each(|script| script.close());
        self.stop_programs();
    }

    /// Ends the programs of the plugins, which would go on without the Host. Nothing can start one afterwards.
    pub fn stop_programs(&self) {
        if let Some(Ok(shelf)) = self.shelf.get() {
            shelf.stop_programs();
        }
    }

    /// The scripts that are in memory.
    pub fn open_scripts(&self) -> Vec<ScriptKey> {
        self.scripts().entries.keys().cloned().collect()
    }

    fn scripts(&self) -> MutexGuard<'_, Scripts> {
        self.scripts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `changed` runs whenever the store may have changed. It must not wait for the desk.
    /// A later watcher of the same name replaces this one.
    pub fn watch_store(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.store_watchers.add(name, changed);
    }

    fn store_changed(&self) {
        self.store_watchers.tell();
    }

    /// What is known without asking any server.
    pub fn store(&self) -> Reported<Store> {
        Ok(Store {
            app: self.app.view(),
            plugins: self.shelf()?.view(),
        })
    }

    pub(crate) fn plugins(&self) -> Reported<Vec<PluginView>> {
        Ok(self.shelf()?.view().plugins)
    }

    /// The shortcuts of plugins that can run now, on the surfaces that `may_use` allows.
    pub fn shortcuts(&self, may_use: impl Fn(Surface) -> bool) -> Reported<Vec<ShortcutsView>> {
        Ok(self.shelf()?.shortcuts(may_use))
    }

    /// Asks for new plugins and a new version of the app. The store shows what comes of it.
    pub fn refresh_store(&self) -> Reported<()> {
        let shelf = self.shelf()?;
        std::thread::scope(|scope| {
            scope.spawn(|| self.app.check(|| self.store_changed()));
            shelf.refresh();
            self.store_changed();
        });
        Ok(())
    }

    /// Installs or updates a plugin that the store offers with this hash. Takes as long as the download.
    /// Nothing is installed if `is_wanted` says no after it.
    pub fn install_plugin(
        &self,
        id: &PluginId,
        sha256: WasmHash,
        is_wanted: impl Fn() -> bool,
    ) -> Reported<()> {
        let shelf = self.shelf()?;
        self.after_change(shelf.install(id, sha256, is_wanted, |id| self.unload_plugin(id)))
    }

    /// Installs a plugin that nobody checked from a URL or a file on this PC.
    pub fn sideload_plugin(&self, from: &str, is_wanted: impl Fn() -> bool) -> Reported<()> {
        let shelf = self.shelf()?;
        self.after_change(shelf.sideload(from, is_wanted, |id| self.unload_plugin(id)))
    }

    pub fn remove_plugin(&self, id: &PluginId) -> Reported<()> {
        let shelf = self.shelf()?;
        self.after_change(shelf.remove(id, |id| self.unload_plugin(id)))
    }

    /// The app starts again if this works.
    pub fn update_app(&self, version: &str) -> Reported<()> {
        // Not needed to keep edits, which are in the journals already.
        self.all_open().iter().for_each(|script| script.flush());
        self.app.install(version, || self.store_changed())
    }

    /// Changes a decision. The plugin is loaded again with it on its next use.
    pub fn decide(
        &self,
        id: &PluginId,
        change: impl FnOnce(&mut Settings, &Manifest) -> viiiv_plugin_host::Result<()>,
    ) -> Reported<()> {
        let shelf = self.shelf()?;
        let mut state = shelf.state();
        let decided = state.decide(id, change);
        if decided.is_ok() {
            self.unload_plugin(id);
        }
        drop(state);
        self.after_change(decided)
    }

    fn unload_plugin(&self, id: &PluginId) {
        self.all_open().iter().for_each(|script| script.unload(id));
    }

    /// Lets the other scripts see what a plugin has put into its data, and shows it there.
    pub(crate) fn share_data(&self, id: &PluginId, from: &Arc<Opened>) {
        for script in self.all_open() {
            if !Arc::ptr_eq(&script, from) && script.reload_data(id) {
                script.changed(&Change::Content { by: None });
            }
        }
    }

    /// Tells it after a failure too, since a part may be done.
    fn after_change(&self, changed: viiiv_plugin_host::Result<()>) -> Reported<()> {
        self.store_changed();
        for script in self.all_open() {
            script.changed(&Change::Content { by: None });
        }
        changed.map_err(Text::from)
    }

    /// The namespaces of the plugins that keep who speaks.
    pub(crate) fn speaker_namespaces(&self) -> Reported<Vec<Namespace>> {
        Ok(self.speaker_keepers()?.into_iter().map(|it| it.1).collect())
    }

    pub(crate) fn speaker_keepers(&self) -> Reported<Vec<(PluginId, Namespace)>> {
        Ok(self.shelf()?.speaker_keepers())
    }

    pub(crate) fn list(&self) -> Reported<&Projects> {
        let open = || Projects::open(&self.dir).map_err(Text::from);
        let list = self.projects.get_or_init(open);
        list.as_ref().map_err(Clone::clone)
    }

    pub(crate) fn shelf(&self) -> Reported<&Shelf> {
        let open = || {
            let address = Address::parse_for_development(&self.catalog)?;
            let key = Some(&self.catalog_key).filter(|key| !key.is_empty());
            let key = key.map(|key| CatalogKey::parse(key)).transpose()?;
            Ok(Shelf::open(self.dir.join("plugins"), address, key)?)
        };
        self.shelf.get_or_init(open).as_ref().map_err(Clone::clone)
    }

    /// Every number is higher than those before.
    pub fn next_number(&self) -> u64 {
        self.numbers.fetch_add(1, Ordering::Relaxed)
    }
}

/// Runs while there are scripts that nobody uses.
fn sweep(desk: &Weak<Desk>, mut wait: Duration) {
    loop {
        std::thread::sleep(wait);
        let Some(desk) = desk.upgrade() else {
            return;
        };
        match desk.sweep() {
            Some(next) => wait = next,
            None => return,
        }
    }
}

#[cfg(test)]
mod tests;
