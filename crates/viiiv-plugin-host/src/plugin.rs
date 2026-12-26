use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};

use viiiv_core::{RowId, Script};

use crate::bindings::PluginPre;
use crate::error::{Error, Failure, Result};
use crate::manifest::Manifest;
use crate::message::{Access, Event, Reply};
use crate::sandbox::{Machine, Sandbox, Usage};
use crate::ui::{UiNode, UiTree};

const MAX_WAITING_CALLS: usize = 64;

pub type Answer<T> = Receiver<Result<T>>;

type Instance = std::result::Result<Sandbox, Failure>;
type Call = Box<dyn FnOnce(&mut Instance) + Send>;

/// A loaded plugin on its own thread, so that no call blocks the caller.
/// After a failure every call fails until the plugin is loaded again.
pub struct Plugin {
    access: Arc<Access>,
    calls: SyncSender<Call>,
}

impl Plugin {
    pub(crate) fn start(
        machine: Arc<Machine>,
        component: PluginPre<Usage>,
        access: Access,
    ) -> Result<Self> {
        let (calls, waiting) = mpsc::sync_channel::<Call>(MAX_WAITING_CALLS);
        std::thread::Builder::new()
            .name(access.manifest.id.as_str().to_owned())
            .spawn(move || {
                let mut instance = Sandbox::new(machine, &component);
                for call in waiting {
                    call(&mut instance);
                }
            })?;
        Ok(Self {
            access: Arc::new(access),
            calls,
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.access.manifest
    }

    pub fn render(&self, script: &Script, row: RowId) -> Result<Answer<UiTree>> {
        let row = self.access.row(script, row)?;
        self.call(move |sandbox| {
            let nodes = sandbox.render(&row)?.into_iter().map(UiNode::from);
            UiTree::try_from(nodes.collect::<Vec<_>>())
        })
    }

    pub fn update(&self, script: &Script, event: Event) -> Result<Answer<Reply>> {
        let event = self.access.event(script, event)?;
        let access = self.access.clone();
        self.call(move |sandbox| access.reply(sandbox.update(&event)?))
    }

    fn call<T: Send + 'static>(
        &self,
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
            let _ = sender.send(result);
        };
        match self.calls.try_send(Box::new(call)) {
            Ok(()) => Ok(answer),
            Err(TrySendError::Full(_)) => Err(Error::Busy),
            Err(TrySendError::Disconnected(_)) => Err(Error::Failed(Failure::Trap)),
        }
    }
}
