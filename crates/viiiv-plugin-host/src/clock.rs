use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use wasmtime::Engine;

pub(crate) const TICKS_PER_LIMIT: u32 = 5;

#[derive(Default)]
struct State {
    running: usize,
    is_closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Advances the epoch of the engine, but only while a plugin is running.
pub(crate) struct Clock(Arc<Shared>);

pub(crate) struct Running<'a>(&'a Shared);

impl Clock {
    pub(crate) fn start(engine: Engine, limit: Duration) -> std::io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let clock = Self(shared.clone());
        let tick = move || {
            loop {
                let is_idle = |state: &mut State| state.running == 0 && !state.is_closed;
                let state = shared
                    .changed
                    .wait_while(shared.lock(), is_idle)
                    .unwrap_or_else(PoisonError::into_inner);
                if state.is_closed {
                    return;
                }
                drop(state);
                std::thread::sleep(limit / TICKS_PER_LIMIT);
                engine.increment_epoch();
            }
        };
        std::thread::Builder::new()
            .name("plugin-clock".to_owned())
            .spawn(tick)?;
        Ok(clock)
    }

    pub(crate) fn run(&self) -> Running<'_> {
        self.0.lock().running += 1;
        self.0.changed.notify_one();
        Running(&self.0)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.0.lock().is_closed = true;
        self.0.changed.notify_one();
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.lock().running -= 1;
    }
}
