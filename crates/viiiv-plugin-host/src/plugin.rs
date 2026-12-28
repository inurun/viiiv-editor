use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use viiiv_core::{ExtValue, RowId, Script};

use crate::bindings::PluginPre;
use crate::error::{Error, Failure, Result};
use crate::folder::{replace, scoped};
use crate::manifest::{Capability, Folder, Manifest};
use crate::message::{Access, Event, MAX_DATA_BYTES, Reply, Seen};
use crate::sandbox::{Machine, Sandbox, Usage};
use crate::ui::{UiNode, UiTree};

const MAX_WAITING_CALLS: usize = 64;
const DATA_NAME: &str = "data";

pub type Answer<T> = Receiver<Result<T>>;

type Instance = std::result::Result<Sandbox, Failure>;
type Call = Box<dyn FnOnce(&mut Instance) + Send>;

/// A loaded plugin on its own thread, so that no call blocks the caller.
/// After a failure every call fails until the plugin is loaded again.
pub struct Plugin {
    access: Arc<Access>,
    data: Mutex<Option<String>>,
    calls: Sender<Call>,
    /// One more reference per waiting call.
    waiting: Arc<()>,
}

impl Plugin {
    pub(crate) fn start(
        machine: Arc<Machine>,
        component: PluginPre<Usage>,
        access: Access,
    ) -> Result<Self> {
        let (calls, waiting) = mpsc::channel::<Call>();
        std::thread::Builder::new()
            .name(access.manifest.id.as_str().to_owned())
            .spawn(move || {
                let mut instance = Sandbox::new(machine, &component);
                for call in waiting {
                    call(&mut instance);
                }
            })?;
        let data_file = data_file(&access);
        Ok(Self {
            data: Mutex::new(read_data(data_file)),
            access: Arc::new(access),
            calls,
            waiting: Arc::new(()),
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.access.manifest
    }

    pub fn approved(&self) -> &BTreeSet<Capability> {
        &self.access.grant.approved
    }

    pub fn render(&self, script: &Script, row: RowId) -> Result<Answer<UiTree>> {
        let waiting = self.wait()?;
        let row = self.access.row(script, row)?;
        let data = self.data().clone();
        let access = self.access.clone();
        self.call(waiting, move |sandbox| {
            let nodes = sandbox.render(&row, data.as_ref())?;
            let nodes: Vec<_> = nodes.into_iter().map(UiNode::from).collect();
            let artifacts = access.place(Folder::Artifacts);
            let has = |path: &str| matches!(artifacts.find(path), Ok(Some(_)));
            UiTree::try_from(nodes)?.mark_ready(has)
        })
    }

    pub fn update(&self, script: &Script, event: Event) -> Result<Answer<Reply>> {
        let waiting = self.wait()?;
        let event = self.access.event(script, event)?;
        let data = self.data().clone();
        let access = self.access.clone();
        self.call(waiting, move |sandbox| {
            let requests = sandbox.update(&event, data.as_ref())?;
            access.reply(event, requests)
        })
    }

    /// What the plugin sees of the row now. Take it when a job starts.
    pub fn see(&self, script: &Script, row: Option<RowId>) -> Result<Seen> {
        self.access.see(script, row)
    }

    pub fn is_current(&self, script: &Script, seen: &Seen) -> bool {
        self.access.is_current(script, seen)
    }

    /// Performs `Reply::data`.
    pub fn write_data(&self, value: Option<ExtValue>) -> io::Result<()> {
        let value = value.map(|value| value.as_json().to_owned());
        let mut data = self.data();
        let folder = &self.access.folders.plugin_data;
        let file = data_file(&self.access);
        match &value {
            Some(value) => {
                fs::create_dir_all(folder)?;
                replace(&file, &[value.as_bytes()])?;
            }
            None => match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            },
        }
        *data = value;
        Ok(())
    }

    /// Follows what the same plugin wrote for another script.
    pub fn reload_data(&self) {
        let mut data = self.data();
        *data = read_data(data_file(&self.access));
    }

    /// The path that an audio node named, if the Host has it.
    pub fn artifact(&self, path: &str) -> io::Result<Option<PathBuf>> {
        self.access.place(Folder::Artifacts).find(path)
    }

    fn data(&self) -> MutexGuard<'_, Option<String>> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Comes before copying rows, so calls that are turned away cost nothing.
    fn wait(&self) -> Result<Arc<()>> {
        if Arc::strong_count(&self.waiting) > MAX_WAITING_CALLS {
            return Err(Error::Busy);
        }
        Ok(self.waiting.clone())
    }

    fn call<T: Send + 'static>(
        &self,
        waiting: Arc<()>,
        run: impl FnOnce(&mut Sandbox) -> Result<T> + Send + 'static,
    ) -> Result<Answer<T>> {
        let (sender, answer) = mpsc::channel();
        let call = move |instance: &mut Instance| {
            let result = match instance {
                Ok(sandbox) => run(sandbox),
                Err(failure) => Err(Error::Failed(*failure)),
            };
            if let Err(Error::Failed(failure)) = result {
                *instance = Err(failure);
            }
            drop(waiting);
            let _ = sender.send(result);
        };
        let stopped = |_| Error::Failed(Failure::Trap);
        self.calls.send(Box::new(call)).map_err(stopped)?;
        Ok(answer)
    }
}

/// What one server returned does not fit another.
fn data_file(access: &Access) -> PathBuf {
    let scope = access.grant.scope(&access.manifest);
    let name = scoped(DATA_NAME, scope.as_deref());
    let folder = &access.folders.plugin_data;
    folder.join(name).with_added_extension("json")
}

/// The data can be made again, so a damaged file counts as none.
fn read_data(path: PathBuf) -> Option<String> {
    let mut json = String::new();
    let file = File::open(path).ok()?;
    let mut limited = file.take(MAX_DATA_BYTES as u64 + 1);
    limited.read_to_string(&mut json).ok()?;
    let is_valid = json.len() <= MAX_DATA_BYTES && ExtValue::parse(json.clone()).is_ok();
    is_valid.then_some(json)
}
