use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use viiiv_plugin_host::Text;

use crate::desk::Reported;
use crate::texts;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    pub notes: String,
}

/// Finds and installs a new version of the app. Both may take long.
pub trait Updates: Send + Sync {
    fn find(&self) -> Reported<Option<Release>>;
    /// Installs what `find` returned last and starts the app again.
    fn install(&self) -> Reported<()>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AppState {
    /// This build has no key to check updates with, such as one for development.
    Unconfigured,
    Unchecked,
    Checking,
    Latest,
    Available {
        release: Release,
    },
    Installing {
        release: Release,
    },
    Failed {
        reason: Text,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppView {
    version: String,
    #[serde(flatten)]
    state: AppState,
}

/// The version of the app and what is known about newer ones.
pub struct App {
    version: String,
    state: Mutex<AppState>,
    updates: Option<Box<dyn Updates>>,
}

impl App {
    pub fn new(version: &str, updates: Option<Box<dyn Updates>>) -> Self {
        let state = match updates {
            Some(_) => AppState::Unchecked,
            None => AppState::Unconfigured,
        };
        Self {
            version: version.to_owned(),
            state: Mutex::new(state),
            updates,
        }
    }

    pub(crate) fn view(&self) -> AppView {
        AppView {
            version: self.version.clone(),
            state: self.state().clone(),
        }
    }

    /// `changed` runs after every new state.
    pub(crate) fn check(&self, changed: impl Fn()) {
        let Some(updates) = &self.updates else {
            return;
        };
        let mut state = self.state();
        if matches!(*state, AppState::Checking | AppState::Installing { .. }) {
            return;
        }
        *state = AppState::Checking;
        drop(state);
        changed();
        let found = match updates.find() {
            Ok(None) => AppState::Latest,
            Ok(Some(release)) => AppState::Available { release },
            Err(reason) => AppState::Failed { reason },
        };
        match &found {
            AppState::Available { release } => {
                tracing::info!(version = release.version, "app update found");
            }
            AppState::Failed { .. } => tracing::warn!("app update check failed"),
            _ => tracing::info!("app is up to date"),
        }
        *self.state() = found;
        changed();
    }

    /// `version` is what the person saw.
    pub(crate) fn install(&self, version: &str, changed: impl Fn()) -> Reported<()> {
        let mut state = self.state();
        let release = match &*state {
            AppState::Available { release } if release.version == version => release.clone(),
            _ => return Err(texts::no_update()),
        };
        let updates = self
            .updates
            .as_ref()
            .ok_or_else(texts::updates_not_configured)?;
        *state = AppState::Installing {
            release: release.clone(),
        };
        drop(state);
        changed();
        tracing::info!(version, "app update started");
        let installed = updates.install();
        if installed.is_err() {
            tracing::error!(version, "app update failed");
            *self.state() = AppState::Available { release };
            changed();
        }
        installed
    }

    fn state(&self) -> MutexGuard<'_, AppState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new(env!("CARGO_PKG_VERSION"), None)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    struct Server {
        answers: Mutex<Vec<Reported<Option<Release>>>>,
        installs: Reported<()>,
    }

    impl Updates for Server {
        fn find(&self) -> Reported<Option<Release>> {
            self.answers.lock().unwrap().remove(0)
        }

        fn install(&self) -> Reported<()> {
            self.installs.clone()
        }
    }

    fn release() -> Release {
        Release {
            version: "2.0.0".to_owned(),
            notes: "news".to_owned(),
        }
    }

    #[test]
    fn a_build_without_a_key_never_asks() {
        let app = App::new("1.0.0", None);
        app.check(|| panic!("nothing changes"));
        let view = serde_json::to_value(app.view()).unwrap();
        assert_eq!(view, json!({ "version": "1.0.0", "state": "unconfigured" }));
        assert!(app.install("2.0.0", || {}).is_err());
    }

    #[test]
    fn every_outcome_of_a_check_is_shown() {
        let answers = vec![
            Err(Text::Plain("offline".to_owned())),
            Ok(None),
            Ok(Some(release())),
        ];
        let updates = Server {
            answers: Mutex::new(answers),
            installs: Ok(()),
        };
        let app = App::new("1.0.0", Some(Box::new(updates)));
        let shown = RefCell::new(Vec::new());
        let changed = || shown.borrow_mut().push(app.view().state);
        for _ in 0..3 {
            app.check(changed);
        }
        let reason = Text::Plain("offline".to_owned());
        let states = [
            AppState::Checking,
            AppState::Failed { reason },
            AppState::Checking,
            AppState::Latest,
            AppState::Checking,
            AppState::Available { release: release() },
        ];
        assert_eq!(*shown.borrow(), states);
        let view = serde_json::to_value(app.view()).unwrap();
        let release = json!({ "version": "2.0.0", "notes": "news" });
        let expected = json!({ "version": "1.0.0", "state": "available", "release": release });
        assert_eq!(view, expected);
    }

    #[test]
    fn only_the_shown_version_is_installed_and_a_failure_can_be_repeated() {
        let updates = Server {
            answers: Mutex::new(vec![Ok(Some(release()))]),
            installs: Err(Text::Plain("bad signature".to_owned())),
        };
        let app = App::new("1.0.0", Some(Box::new(updates)));
        assert!(app.install("2.0.0", || {}).is_err());
        app.check(|| {});
        assert!(app.install("3.0.0", || panic!("nothing changes")).is_err());
        assert_eq!(
            app.install("2.0.0", || {}).unwrap_err().get("en"),
            "bad signature"
        );
        assert_eq!(app.view().state, AppState::Available { release: release() });
    }
}
