use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use viiiv_plugin_host::{
    Capability, Folders, Installed, Limits, Manifest, Origin, Plugin, PluginId, Registry, Result,
    Runtime, Settings, Tier, Wasm,
};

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

/// The plugins that come with the app, and what the person decided about them.
pub(crate) struct Shelf {
    dir: PathBuf,
    runtime: Runtime,
    registry: Registry,
    settings: Mutex<Settings>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginView {
    id: PluginId,
    version: String,
    tier: Tier,
    is_enabled: bool,
    approved: BTreeSet<Capability>,
    pending: BTreeSet<Capability>,
    endpoints: Vec<EndpointView>,
}

#[derive(Serialize)]
struct EndpointView {
    name: String,
    declared: Origin,
    origin: Origin,
}

impl Shelf {
    pub(crate) fn open(dir: PathBuf) -> Result<Self> {
        let runtime = Runtime::open(&dir.join("cache"), Limits::default())?;
        let mut registry = Registry::default();
        for (wasm, source) in [
            (embedded!("plain-speaker"), Tier::BuiltIn),
            (embedded!("voicevox"), Tier::Official),
        ] {
            registry.add(runtime.inspect(wasm, source)?)?;
        }
        Ok(Self {
            settings: Mutex::new(Settings::open(dir.join("settings.json"))?),
            dir,
            runtime,
            registry,
        })
    }

    pub(crate) fn view(&self) -> Vec<PluginView> {
        let settings = self.settings();
        let manifests = self.registry.iter().map(Installed::manifest);
        manifests
            .map(|manifest| view(manifest, &settings))
            .collect()
    }

    pub(crate) fn enabled(&self) -> Vec<PluginId> {
        let settings = self.settings();
        let manifests = self.registry.iter().map(Installed::manifest);
        manifests
            .filter(|manifest| settings.is_enabled(manifest))
            .map(|manifest| manifest.id.clone())
            .collect()
    }

    /// While `settings` is locked no decision can change, so a plugin never runs with a revoked one.
    pub(crate) fn load(
        &self,
        settings: &Settings,
        id: &PluginId,
        project: PathBuf,
    ) -> std::result::Result<Plugin, String> {
        let installed = self.installed(id)?;
        let manifest = installed.manifest();
        if !settings.is_enabled(manifest) {
            return Err(format!("{} is not enabled", id.as_str()));
        }
        let folders = Folders {
            project,
            plugin_data: self.dir.join("data").join(id.as_str()),
        };
        let plugin = self
            .runtime
            .load(installed, settings.grant(manifest), folders);
        plugin.map_err(|error| error.to_string())
    }

    pub(crate) fn installed(&self, id: &PluginId) -> std::result::Result<&Installed, String> {
        let missing = || format!("{} is not installed", id.as_str());
        self.registry.get(id).ok_or_else(missing)
    }

    pub(crate) fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn view(manifest: &Manifest, settings: &Settings) -> PluginView {
    let grant = settings.grant(manifest);
    let endpoints = manifest.capabilities.iter().filter_map(|c| match c {
        Capability::ConnectHttp(endpoint) => Some(endpoint),
        Capability::ReadExt(_) | Capability::RunCommand(_) => None,
    });
    PluginView {
        id: manifest.id.clone(),
        version: manifest.version.to_string(),
        tier: manifest.tier,
        is_enabled: settings.is_enabled(manifest),
        pending: settings.pending(manifest),
        endpoints: endpoints
            .map(|endpoint| EndpointView {
                name: endpoint.name.clone(),
                declared: endpoint.origin.clone(),
                origin: grant
                    .origins
                    .get(&endpoint.name)
                    .unwrap_or(&endpoint.origin)
                    .clone(),
            })
            .collect(),
        approved: grant.approved,
    }
}
