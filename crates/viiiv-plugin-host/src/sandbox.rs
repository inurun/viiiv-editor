use std::sync::Arc;

use wasmtime::{Engine, ResourceLimiter, Store, Trap};

use crate::bindings::exports::viiiv::plugin::api;
use crate::bindings::{Plugin as Bindings, PluginPre};
use crate::clock::{Clock, TICKS_PER_LIMIT};
use crate::error::{Error, Failure, Result};
use crate::runtime::Limits;

const MAX_TABLE_ELEMENTS: usize = 100_000;
const MAX_INSTANCES: usize = 8;
const MAX_TABLES: usize = 4;
const MAX_MEMORIES: usize = 1;

pub(crate) struct Machine {
    pub(crate) engine: Engine,
    pub(crate) clock: Clock,
    pub(crate) limits: Limits,
}

pub(crate) struct Usage {
    memory: usize,
    max_memory: usize,
    table_elements: usize,
    is_exceeded: bool,
}

impl Usage {
    fn admit(&mut self, is_admitted: bool) -> wasmtime::Result<bool> {
        self.is_exceeded |= !is_admitted;
        Ok(is_admitted)
    }
}

impl ResourceLimiter for Usage {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = (self.memory - current).saturating_add(desired);
        let is_admitted = total <= self.max_memory;
        if is_admitted {
            self.memory = total;
        }
        self.admit(is_admitted)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = (self.table_elements - current).saturating_add(desired);
        let is_admitted = total <= MAX_TABLE_ELEMENTS;
        if is_admitted {
            self.table_elements = total;
        }
        self.admit(is_admitted)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }
}

/// One instance that can reach nothing but its own memory.
pub(crate) struct Sandbox {
    machine: Arc<Machine>,
    store: Store<Usage>,
    bindings: Bindings,
}

impl Sandbox {
    pub(crate) fn new(
        machine: Arc<Machine>,
        component: &PluginPre<Usage>,
    ) -> std::result::Result<Self, Failure> {
        let usage = Usage {
            memory: 0,
            max_memory: machine.limits.memory_bytes,
            table_elements: 0,
            is_exceeded: false,
        };
        let mut store = Store::new(&machine.engine, usage);
        store.limiter(|usage| usage);
        store.set_hostcall_fuel(machine.limits.result_bytes);
        let bindings =
            run(&machine, &mut store, |store| component.instantiate(store)).map_err(|failure| {
                match failure {
                    // Without a result yet, only the counts in `Usage` can be the reason.
                    Failure::InvalidResult => Failure::OutOfMemory,
                    failure => failure,
                }
            })?;
        Ok(Self {
            machine,
            store,
            bindings,
        })
    }

    pub(crate) fn describe(&mut self) -> Result<api::Manifest> {
        self.call(|api, store| api.call_describe(store))
    }

    pub(crate) fn render(
        &mut self,
        view: &api::View,
        context: &api::Context,
    ) -> Result<Vec<api::UiNode>> {
        self.call(|api, store| api.call_render(store, view, context))
    }

    pub(crate) fn update(
        &mut self,
        event: &api::Event,
        context: &api::Context,
    ) -> Result<Vec<api::Request>> {
        let answer = self.call(|api, store| api.call_update(store, event, context))?;
        answer.or_else(|reason| Err(Error::Refused(reason.try_into()?)))
    }

    fn call<T>(
        &mut self,
        call: impl FnOnce(&api::Guest, &mut Store<Usage>) -> wasmtime::Result<T>,
    ) -> Result<T> {
        let api = self.bindings.viiiv_plugin_api();
        run(&self.machine, &mut self.store, |store| call(api, store)).map_err(Error::Failed)
    }
}

fn run<T>(
    machine: &Machine,
    store: &mut Store<Usage>,
    call: impl FnOnce(&mut Store<Usage>) -> wasmtime::Result<T>,
) -> std::result::Result<T, Failure> {
    store.data_mut().is_exceeded = false;
    // The current tick may be about to end.
    store.set_epoch_deadline(u64::from(TICKS_PER_LIMIT) + 1);
    let running = machine.clock.run();
    let result = call(store);
    drop(running);
    result.map_err(|error| match error.downcast_ref::<Trap>() {
        _ if store.data().is_exceeded => Failure::OutOfMemory,
        Some(Trap::Interrupt) => Failure::Timeout,
        Some(_) => Failure::Trap,
        None => Failure::InvalidResult,
    })
}
