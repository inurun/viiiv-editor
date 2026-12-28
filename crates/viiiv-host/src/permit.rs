use std::sync::Arc;

use crate::desk::Reported;

const NOT_ALLOWED: &str = "this is not allowed anymore";

type Guard = dyn Fn(&mut dyn FnMut()) + Send + Sync;

/// Whether a person may still do what they have begun. A plugin works on long after they asked for it.
#[derive(Clone)]
pub struct Permit(Option<Arc<Guard>>);

impl Permit {
    /// For the person at this PC.
    pub fn always() -> Self {
        Self(None)
    }

    /// `guard` runs what it is given only if that is allowed, and lets nobody forbid it meanwhile.
    /// The script may be locked by then.
    pub fn new(guard: impl Fn(&mut dyn FnMut()) + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(guard)))
    }

    pub(crate) fn run<T>(&self, run: impl FnOnce() -> T) -> Reported<T> {
        let Some(guard) = &self.0 else {
            return Ok(run());
        };
        let (mut run, mut done) = (Some(run), None);
        guard(&mut || done = run.take().map(|run| run()));
        done.ok_or_else(|| NOT_ALLOWED.to_owned())
    }
}
