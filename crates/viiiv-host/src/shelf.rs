use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tracing::{info, warn};
use viiiv_core::Namespace;
use viiiv_plugin_host::{
    Address, Capability, Catalog, CatalogKey, Category, Entry, Error, Folders, Installed, Limits,
    Manifest, Origin, Package, Packages, Plugin, PluginId, ProgramPath, Registry, Result, Runtime,
    Settings, Shortcut, Source, Surface, Text, Tier, Wasm, WasmHash, download, read_wasm, stage,
};

use crate::projects::ScriptKey;
use crate::texts;

/// Far longer than any job.
const WORK_LIFETIME: Duration = Duration::from_hours(24);
const SPEAKER_NAMESPACE: &str = "speaker";

macro_rules! embedded {
    ($name:literal) => {
        Wasm::Embedded(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/",
            $name,
            ".wasm"
        )))
    };
}

/// A plugin that comes with the app. Only a built-in one is installed by itself.
struct Bundled {
    entry: Entry,
    installed: Installed,
}

/// The plugins of this PC, what the person decided about them, and what the store offers.
pub(crate) struct Shelf {
    dir: PathBuf,
    address: Address,
    /// No catalog can be verified without it, so none is asked for.
    key: Option<CatalogKey>,
    runtime: Runtime,
    bundled: Vec<Bundled>,
    /// Held while a file is on its way into the index.
    installing: Mutex<()>,
    state: Mutex<State>,
}

pub(crate) struct State {
    registry: Registry,
    settings: Settings,
    packages: Packages,
    catalog: Option<Catalog>,
    catalog_state: CatalogState,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum CatalogState {
    /// This build has no key to verify a catalog with.
    Unconfigured,
    Unread,
    Read,
    Failed {
        reason: Text,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    id: PluginId,
    /// The id if the store does not know the plugin.
    name: Text,
    description: Text,
    category: Category,
    /// Where it shows something while it is enabled.
    surfaces: Vec<Surface>,
    keeps_speakers: bool,
    shortcuts: Vec<Shortcut>,
    version: String,
    tier: Tier,
    is_sideloaded: bool,
    is_enabled: bool,
    approved: BTreeSet<Capability>,
    pending: BTreeSet<Capability>,
    endpoints: Vec<EndpointView>,
    programs: Vec<ProgramView>,
    update: Option<OfferView>,
    /// The store has this plugin in another tier, so it is no update.
    moved_to: Option<Tier>,
}

/// What a person can start with keys now.
#[derive(Serialize)]
pub struct ShortcutsView {
    id: PluginId,
    name: Text,
    tier: Tier,
    shortcuts: Vec<Shortcut>,
}

#[derive(Serialize)]
struct EndpointView {
    name: String,
    declared: Origin,
    origin: Origin,
    /// Only if the server wants one.
    login: Option<LoginView>,
}

/// The password stays in the settings.
#[derive(Serialize)]
struct LoginView {
    /// Nothing until a person gives one for the server in use.
    user: Option<String>,
}

#[derive(Serialize)]
struct ProgramView {
    name: String,
    /// Where it is if a person has chosen nothing. Nothing if it can only be in `PATH`.
    usual: Option<PathBuf>,
    chosen: Option<ProgramPath>,
}

#[derive(Serialize)]
pub struct OfferView {
    id: PluginId,
    name: Text,
    description: Text,
    category: Category,
    /// Where it will show something. Nothing if the catalog does not say.
    surfaces: Vec<Surface>,
    version: String,
    tier: Tier,
    /// Names exactly this offer when it is installed.
    sha256: WasmHash,
}

impl From<&Entry> for OfferView {
    fn from(entry: &Entry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.name.clone(),
            description: entry.description.clone(),
            category: entry.category,
            surfaces: entry.surfaces.clone(),
            version: entry.version.to_string(),
            tier: entry.tier,
            sha256: entry.sha256,
        }
    }
}

#[derive(Serialize)]
pub struct StoreView {
    pub(crate) plugins: Vec<PluginView>,
    /// What is not installed.
    pub(crate) offers: Vec<OfferView>,
    pub(crate) catalog: CatalogState,
}

impl Shelf {
    pub(crate) fn open(dir: PathBuf, address: Address, key: Option<CatalogKey>) -> Result<Self> {
        let runtime = Runtime::open(&dir.join("cache"), Limits::default())?;
        let bundled = [
            (
                embedded!("plain-speaker"),
                Tier::BuiltIn,
                Category::Speakers,
                texts::plain_speaker(),
                texts::plain_speaker_does(),
            ),
            (
                embedded!("timeline"),
                Tier::BuiltIn,
                Category::Visuals,
                texts::timeline(),
                texts::timeline_does(),
            ),
            (
                embedded!("templates"),
                Tier::BuiltIn,
                Category::Other,
                texts::templates(),
                texts::templates_does(),
            ),
            (
                embedded!("audio-export"),
                Tier::BuiltIn,
                Category::Export,
                texts::audio_export(),
                texts::audio_export_does(),
            ),
            (
                embedded!("subtitle"),
                Tier::BuiltIn,
                Category::Export,
                texts::subtitles(),
                texts::subtitles_does(),
            ),
            (
                embedded!("voicevox"),
                Tier::Official,
                Category::Speakers,
                Text::Plain("VOICEVOX".to_owned()),
                texts::voicevox_does(),
            ),
            (
                embedded!("coeiroink"),
                Tier::Official,
                Category::Speakers,
                Text::Plain("COEIROINK".to_owned()),
                texts::coeiroink_does(),
            ),
            (
                embedded!("voisona"),
                Tier::Official,
                Category::Speakers,
                Text::Plain("VoiSona".to_owned()),
                texts::voisona_does(),
            ),
            (
                embedded!("voicepeak"),
                Tier::Official,
                Category::Speakers,
                Text::Plain("VOICEPEAK".to_owned()),
                texts::voicepeak_does(),
            ),
            (
                embedded!("aivoice2"),
                Tier::Official,
                Category::Speakers,
                Text::Plain("A.I.VOICE2".to_owned()),
                texts::aivoice2_does(),
            ),
            (
                embedded!("cloud-check"),
                Tier::Official,
                Category::Writing,
                texts::cloud_check(),
                texts::cloud_check_does(),
            ),
            (
                embedded!("cloud-prosody"),
                Tier::Official,
                Category::Speakers,
                texts::cloud_prosody(),
                texts::cloud_prosody_does(),
            ),
        ];
        let bundled = bundled.map(|(wasm, tier, category, name, description)| {
            let installed = runtime.inspect(wasm, tier)?;
            let Manifest {
                id,
                version,
                surfaces,
                ..
            } = installed.manifest();
            let entry = Entry {
                id: id.clone(),
                version: version.clone(),
                tier,
                name,
                description,
                category,
                surfaces: surfaces.iter().copied().collect(),
                url: String::new(),
                sha256: installed.sha256(),
            };
            Ok(Bundled { entry, installed })
        });
        let bundled = bundled.into_iter().collect::<Result<Vec<_>>>()?;
        let mut registry = Registry::default();
        for Bundled { entry, installed } in &bundled {
            if entry.tier == Tier::BuiltIn {
                registry.add(installed.clone())?;
            }
        }
        let packages = Packages::open(dir.join("packages"))?;
        for (id, package) in packages.iter() {
            let added = reopen(&runtime, &packages, id, package).and_then(|installed| {
                let version = &installed.manifest().version;
                let bundled = registry.get(id).map(|bundled| &bundled.manifest().version);
                // An update of the app may bring a newer built-in plugin than the store did.
                if bundled.is_none_or(|bundled| bundled < version) {
                    registry.put(installed)?;
                }
                Ok(())
            });
            if let Err(error) = added {
                warn!(plugin = id.as_str(), error = error.kind(), "plugin skipped");
            }
        }
        for manifest in registry.iter().map(Installed::manifest) {
            info!(plugin = manifest.id.as_str(), version = %manifest.version, tier = ?manifest.tier, "plugin found");
        }
        let state = State {
            registry,
            settings: Settings::open(dir.join("settings.json"))?,
            packages,
            catalog: None,
            catalog_state: match key {
                Some(_) => CatalogState::Unread,
                None => CatalogState::Unconfigured,
            },
        };
        let shelf = Self {
            dir,
            address,
            key,
            runtime,
            bundled,
            installing: Mutex::default(),
            state: Mutex::new(state),
        };
        shelf.sweep(&shelf.state());
        shelf.sweep_work();
        Ok(shelf)
    }

    pub(crate) fn stop_programs(&self) {
        self.runtime.stop_programs();
    }

    pub(crate) fn view(&self) -> StoreView {
        let state = self.state();
        let offers = self.offers(&state);
        let offer_of = |manifest: &Manifest| {
            let mut offers = offers.iter();
            offers.find(|offer| offer.id == manifest.id).copied()
        };
        let manifests = state.registry.iter().map(Installed::manifest);
        let plugins = manifests.map(|manifest| state.view(manifest, offer_of(manifest)));
        let is_new = |offer: &&&Entry| state.registry.get(&offer.id).is_none();
        StoreView {
            plugins: plugins.collect(),
            offers: offers.iter().filter(is_new).map(|o| (*o).into()).collect(),
            catalog: state.catalog_state.clone(),
        }
    }

    /// The shortcuts on the surfaces that `may_use` allows. Those of a disabled plugin, or of one that waits for approval, are left out.
    pub(crate) fn shortcuts(&self, may_use: impl Fn(Surface) -> bool) -> Vec<ShortcutsView> {
        let plugins = self.view().plugins.into_iter();
        let ready = plugins.filter(|plugin| plugin.is_enabled && plugin.pending.is_empty());
        let views = ready.map(|plugin| {
            let mut shortcuts = plugin.shortcuts;
            shortcuts.retain(|shortcut| may_use(shortcut.surface));
            ShortcutsView {
                id: plugin.id,
                name: plugin.name,
                tier: plugin.tier,
                shortcuts,
            }
        });
        views.filter(|view| !view.shortcuts.is_empty()).collect()
    }

    /// The newest offer of every plugin. Only this app can bring a new built-in plugin.
    fn offers<'a>(&'a self, state: &'a State) -> Vec<&'a Entry> {
        let is_built_in = |entry: &Entry| {
            let mut bundled = self.bundled.iter().map(|bundled| &bundled.entry);
            bundled.any(|bundled| bundled.tier == Tier::BuiltIn && bundled.id == entry.id)
        };
        let listed = state.catalog.iter().flat_map(Catalog::entries);
        let listed = listed.filter(|entry| entry.tier != Tier::BuiltIn || is_built_in(entry));
        let mut offers: Vec<&Entry> = Vec::new();
        for entry in self.bundled.iter().map(|b| &b.entry).chain(listed) {
            match offers.iter_mut().find(|offer| offer.id == entry.id) {
                Some(offer) if entry.version > offer.version => *offer = entry,
                Some(_) => {}
                None => offers.push(entry),
            }
        }
        offers
    }

    /// Asks the source for its catalog. The last one stays if that fails.
    pub(crate) fn refresh(&self) {
        let Some(key) = &self.key else {
            return;
        };
        let fetched = Catalog::fetch(&self.address, key);
        let mut state = self.state();
        state.catalog_state = match fetched {
            Ok(catalog) => {
                info!(plugins = catalog.entries().len(), "catalog read");
                state.catalog = Some(catalog);
                CatalogState::Read
            }
            Err(error) => {
                warn!(error = error.kind(), "catalog not read");
                CatalogState::Failed {
                    reason: error.into(),
                }
            }
        };
    }

    /// Installs or updates what the person saw as an offer. `is_wanted` is asked after the download.
    pub(crate) fn install(
        &self,
        id: &PluginId,
        sha256: WasmHash,
        is_wanted: impl Fn() -> bool,
        unload: impl FnOnce(&PluginId),
    ) -> Result<()> {
        let state = self.state();
        let offers = self.offers(&state).into_iter();
        let mut offers = offers.filter(|offer| offer.id == *id && offer.sha256 == sha256);
        let entry = offers.next().cloned();
        let entry = entry.ok_or_else(|| Error::Denied(texts::not_offered()))?;
        let catalog = state.catalog.clone();
        drop(state);

        let mut bundled = self.bundled.iter();
        let wasm = match bundled.find(|bundled| bundled.entry == entry) {
            Some(bundled) => bundled.installed.wasm()?.into_owned(),
            None => catalog
                .ok_or_else(|| Error::Denied(texts::no_catalog()))?
                .download(&entry)?,
        };
        let check = |manifest: &Manifest| {
            entry.describes(manifest)?;
            still(&is_wanted)
        };
        self.put(&wasm, entry.tier, Source::Catalog, check, unload)
    }

    /// Installs a plugin that nobody vouches for from a URL or a file on this PC.
    pub(crate) fn sideload(
        &self,
        from: &str,
        is_wanted: impl Fn() -> bool,
        unload: impl FnOnce(&PluginId),
    ) -> Result<()> {
        let from = from.trim();
        let wasm = if from.contains("://") {
            // Otherwise a paired device could use the services of this PC.
            let address = if self.address.is_for_development() {
                Address::parse_for_development(from)?
            } else {
                Address::parse(from)?
            };
            download(&address)?
        } else {
            read_wasm(&sideload_path(from)?)?
        };
        self.put(
            &wasm,
            Tier::ThirdParty,
            Source::Sideload,
            |_| still(&is_wanted),
            unload,
        )
    }

    fn put(
        &self,
        wasm: &[u8],
        tier: Tier,
        source: Source,
        check: impl FnOnce(&Manifest) -> Result<()>,
        unload: impl FnOnce(&PluginId),
    ) -> Result<()> {
        let installing = &self.installing;
        let _turn = installing.lock().unwrap_or_else(PoisonError::into_inner);
        let put = || {
            let (path, sha256) = stage(&self.dir.join("packages"), wasm)?;
            let installed = self.runtime.inspect(&path, tier)?;
            let manifest = installed.manifest().clone();
            check(&manifest)?;
            let reserved = self.bundled.iter().map(|b| b.installed.manifest());
            if let Some(owner) = { reserved }.find(|owner| manifest.clashes_with(owner)) {
                return Err(Error::Taken(owner.namespace.as_str().to_owned()));
            }
            let id = manifest.id.clone();
            let mut state = self.state();
            let state = &mut *state;
            state.registry.check(&manifest)?;
            let old = state.registry.get(&id).map(Installed::manifest);
            let is_vouched = source == Source::Catalog;
            if is_vouched && old.is_some_and(|old| old.version >= manifest.version) {
                return Err(Error::Denied(texts::already_installed()));
            }
            let is_update = old.is_some() && is_vouched && !state.is_sideloaded(&id);
            let earlier = state.settings.clone();
            // Comes first, so that an interrupted update has too few approvals rather than too many.
            if is_update {
                state.settings.carry_over(&manifest)?;
            } else {
                state.settings.forget(&id)?;
            }
            // What is loaded still has the old approvals.
            unload(&id);
            if !is_update {
                self.forget_data(&id)?;
            }
            let package = Package {
                tier,
                source,
                sha256,
            };
            if let Err(error) = state.packages.put(id.clone(), package) {
                // The old version stays, and so does what it may do.
                if is_update {
                    state.settings.restore(earlier)?;
                }
                return Err(error);
            }
            state.registry.put(installed)?;
            if !is_update {
                state.settings.set_enabled(&manifest, true)?;
            }
            info!(plugin = id.as_str(), version = %manifest.version, ?tier, ?source, is_update, "plugin installed");
            Ok(())
        };
        let result = put();
        if let Err(error) = &result {
            warn!(?tier, ?source, error = error.kind(), "plugin not installed");
        }
        self.sweep(&self.state());
        result
    }

    /// Keeps everything in projects, so the plugin finds its data if it is installed again.
    pub(crate) fn remove(&self, id: &PluginId, unload: impl FnOnce(&PluginId)) -> Result<()> {
        let installing = &self.installing;
        let _turn = installing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.state();
        let state = &mut *state;
        let tier = state.installed(id)?.manifest().tier;
        if tier == Tier::BuiltIn {
            return Err(Error::Denied(texts::built_in()));
        }
        state.settings.forget(id)?;
        // What is loaded still has the old approvals.
        unload(id);
        self.forget_data(id)?;
        state.packages.remove(id)?;
        state.registry.remove(id);
        self.sweep(state);
        info!(plugin = id.as_str(), ?tier, "plugin removed");
        Ok(())
    }

    /// Plugin Data goes too, because another plugin may take the same id later.
    fn forget_data(&self, id: &PluginId) -> Result<()> {
        match fs::remove_dir_all(self.data_of(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Files that stay after a failure cost only space until the next time.
    fn sweep(&self, state: &State) {
        let bundled = self.bundled.iter().map(|bundled| bundled.entry.sha256);
        let installed = state.packages.iter().map(|(_, package)| package.sha256);
        let used: Vec<_> = bundled.chain(installed).collect();
        let _ = state.packages.sweep();
        let _ = self.runtime.sweep(&used);
    }

    /// A program that was running when the app ended has left its folder.
    fn sweep_work(&self) {
        let folders = fs::read_dir(self.dir.join("work")).into_iter().flatten();
        for folder in folders.flatten() {
            let modified = folder.metadata().and_then(|metadata| metadata.modified());
            let age = modified.map(|modified| modified.elapsed().unwrap_or_default());
            // Another process may still use a newer one.
            if age.is_ok_and(|age| age > WORK_LIFETIME) {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }

    fn data_of(&self, id: &PluginId) -> PathBuf {
        self.dir.join("data").join(id.as_str())
    }

    /// The enabled plugins that show something at `surface`, with the namespaces that they write to.
    pub(crate) fn enabled(&self, surface: Surface) -> Vec<(PluginId, Namespace)> {
        self.enabled_where(|manifest| manifest.surfaces.contains(&surface))
    }

    pub(crate) fn speaker_keepers(&self) -> Vec<(PluginId, Namespace)> {
        self.enabled_where(keeps_speakers)
    }

    fn enabled_where(&self, is_meant: impl Fn(&Manifest) -> bool) -> Vec<(PluginId, Namespace)> {
        let state = self.state();
        let manifests = state.registry.iter().map(Installed::manifest);
        manifests
            .filter(|manifest| is_meant(manifest))
            .filter(|manifest| state.settings.is_enabled(manifest))
            .map(|manifest| (manifest.id.clone(), manifest.namespace.clone()))
            .collect()
    }

    /// While `state` is locked no decision can change, so a plugin never runs with a revoked one.
    pub(crate) fn load(
        &self,
        state: &State,
        id: &PluginId,
        project: PathBuf,
        script: &ScriptKey,
    ) -> Result<Plugin> {
        let installed = state.installed(id)?;
        let manifest = installed.manifest();
        if !state.settings.is_enabled(manifest) {
            return Err(Error::Denied(texts::not_enabled(id.as_str())));
        }
        let folders = Folders {
            project,
            plugin_data: self.data_of(id),
            work: self.dir.join("work"),
        };
        let grant = state.settings.grant(manifest);
        self.runtime
            .load(installed, grant, folders, script.opaque_id())
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    pub(crate) fn decide(
        &mut self,
        id: &PluginId,
        change: impl FnOnce(&mut Settings, &Manifest) -> Result<()>,
    ) -> Result<()> {
        let manifest = self.installed(id)?.manifest().clone();
        change(&mut self.settings, &manifest)?;
        let is_enabled = self.settings.is_enabled(&manifest);
        let approved = self.settings.grant(&manifest).approved.len();
        let pending = self.settings.pending(&manifest).len();
        info!(
            plugin = id.as_str(),
            is_enabled, approved, pending, "plugin decided"
        );
        Ok(())
    }

    fn installed(&self, id: &PluginId) -> Result<&Installed> {
        let missing = || Error::Denied(texts::not_installed(id.as_str()));
        self.registry.get(id).ok_or_else(missing)
    }

    fn is_sideloaded(&self, id: &PluginId) -> bool {
        let package = self.packages.get(id);
        package.is_some_and(|package| package.source == Source::Sideload)
    }

    fn view(&self, manifest: &Manifest, offer: Option<&Entry>) -> PluginView {
        let grant = self.settings.grant(manifest);
        let endpoints = manifest.capabilities.iter().filter_map(|c| match c {
            Capability::ConnectHttp(endpoint) => Some(endpoint),
            Capability::ReadExt(_)
            | Capability::ManageSettings
            | Capability::ReadVoices
            | Capability::RunCommand(_)
            | Capability::CallCloud(_) => None,
        });
        let commands = manifest.capabilities.iter().filter_map(Capability::command);
        let programs: BTreeMap<_, _> = commands
            .map(|command| {
                let view = ProgramView {
                    name: command.program.clone(),
                    usual: command.usual_place().map(Into::into),
                    chosen: grant.programs.get(&command.program).cloned(),
                };
                (&command.program, view)
            })
            .collect();
        let surfaces: Vec<_> = manifest.surfaces.iter().copied().collect();
        PluginView {
            id: manifest.id.clone(),
            name: offer.map_or_else(
                || Text::Plain(manifest.id.as_str().to_owned()),
                |o| o.name.clone(),
            ),
            description: offer.map_or_else(
                || Text::Plain(String::new()),
                |offer| offer.description.clone(),
            ),
            category: offer.map_or_else(|| Category::of(&surfaces), |offer| offer.category),
            surfaces,
            keeps_speakers: keeps_speakers(manifest),
            shortcuts: manifest.shortcuts.clone(),
            version: manifest.version.to_string(),
            tier: manifest.tier,
            is_sideloaded: self.is_sideloaded(&manifest.id),
            is_enabled: self.settings.is_enabled(manifest),
            pending: self.settings.pending(manifest),
            endpoints: endpoints
                .map(|endpoint| {
                    let origin = grant.origins.get(&endpoint.name);
                    let origin = origin.unwrap_or(&endpoint.origin);
                    let login = grant.login(&endpoint.name, origin);
                    EndpointView {
                        name: endpoint.name.clone(),
                        declared: endpoint.origin.clone(),
                        login: endpoint.has_login.then(|| LoginView {
                            user: login.map(|login| login.user.clone()),
                        }),
                        origin: origin.clone(),
                    }
                })
                .collect(),
            programs: programs.into_values().collect(),
            moved_to: offer
                .map(|offer| offer.tier)
                .filter(|tier| *tier != manifest.tier),
            update: offer
                .filter(|offer| is_update(offer, manifest))
                .map(OfferView::from),
            approved: grant.approved,
        }
    }
}

/// The others at the picker only have voices, even if they also have something for a line.
fn keeps_speakers(manifest: &Manifest) -> bool {
    let has = |surface| manifest.surfaces.contains(&surface);
    let has_both = has(Surface::SpeakerPicker) && has(Surface::LineForm);
    has_both && manifest.namespace.as_str() == SPEAKER_NAMESPACE
}

fn is_update(offer: &Entry, manifest: &Manifest) -> bool {
    offer.tier == manifest.tier && offer.version > manifest.version
}

/// A file that was changed since it was installed is not run.
fn reopen(
    runtime: &Runtime,
    packages: &Packages,
    id: &PluginId,
    package: &Package,
) -> Result<Installed> {
    let installed = runtime.inspect(&packages.path(package.sha256), package.tier)?;
    if installed.sha256() != package.sha256 {
        return Err(Error::Changed);
    }
    if installed.manifest().id != *id {
        return Err(Error::Denied(texts::another_plugin()));
    }
    Ok(installed)
}

/// Even looking at a path of another PC would send it the credentials of this user on Windows.
fn sideload_path(text: &str) -> Result<PathBuf> {
    let path = PathBuf::from(text);
    // Windows takes any mix of both separators for the start of such a path.
    let is_remote = text.chars().take_while(|c| matches!(c, '/' | '\\')).count() > 1;
    if path.is_absolute() && !is_remote && path.extension().is_some_and(|e| e == "wasm") {
        return Ok(path);
    }
    Err(Error::Denied(texts::not_a_plugin_file()))
}

fn still(is_wanted: impl Fn() -> bool) -> Result<()> {
    is_wanted()
        .then_some(())
        .ok_or_else(|| Error::Denied(texts::device_gone()))
}
