use std::sync::{Mutex, MutexGuard, PoisonError};

/// Keeps what the windows ask until the app may touch its data, so that they wait and do not fail.
pub(crate) struct Gate<T>(Mutex<Option<Vec<T>>>);

impl<T> Gate<T> {
    pub(crate) fn closed() -> Self {
        Self(Mutex::new(Some(Vec::new())))
    }

    /// Gives `asked` back if it can be answered now.
    pub(crate) fn pass(&self, asked: T) -> Option<T> {
        match self.waiting().as_mut() {
            Some(waiting) => {
                waiting.push(asked);
                None
            }
            None => Some(asked),
        }
    }

    /// Returns what has waited, in its order.
    pub(crate) fn open(&self) -> Vec<T> {
        self.waiting().take().unwrap_or_default()
    }

    fn waiting(&self) -> MutexGuard<'_, Option<Vec<T>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_early_is_answered_once_it_opens() {
        let gate = Gate::closed();
        assert_eq!((gate.pass(1), gate.pass(2)), (None, None));
        assert_eq!(gate.open(), [1, 2]);
        assert_eq!(gate.pass(3), Some(3));
        assert!(gate.open().is_empty());
    }
}
