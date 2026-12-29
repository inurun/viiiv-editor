use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tracing::warn;
use viiiv_plugin_host::Keys;

use crate::desk::{Reported, Watchers};
use crate::private::save_private;

const MAX_COMMANDS: usize = 2_000;
const MAX_COMMAND_BYTES: usize = 201;

/// The keys that the person has chosen for a command, by its id. Nothing if it has none on purpose.
/// The ids are not checked against anything, so a plugin finds its keys if it is installed again.
type Chosen = BTreeMap<String, Option<Keys>>;

/// The keys of this PC. The desk does not know them, so no device can read or change them.
pub struct Keybindings {
    path: PathBuf,
    /// Held while the file is read and written.
    turn: Mutex<()>,
    watchers: Watchers,
}

impl Keybindings {
    /// `dir` is the folder for data of this app on this PC.
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("keybindings.json"),
            turn: Mutex::default(),
            watchers: Watchers::default(),
        }
    }

    pub fn chosen(&self) -> Reported<Chosen> {
        let _turn = self.turn();
        self.read()
    }

    /// `None` leaves the command without keys.
    pub fn choose(&self, command: String, keys: Option<Keys>) -> Reported<()> {
        if !is_command(&command) {
            return Err(format!("not a command: {command:?}"));
        }
        self.change(|chosen| {
            chosen.insert(command, keys);
        })
    }

    /// Goes back to the default keys.
    pub fn reset(&self, command: &str) -> Reported<()> {
        self.change(|chosen| {
            chosen.remove(command);
        })
    }

    pub fn reset_all(&self) -> Reported<()> {
        self.change(BTreeMap::clear)
    }

    /// `changed` runs after every change. A later watcher of the same name replaces this one.
    pub fn watch(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.watchers.add(name, changed);
    }

    fn change(&self, change: impl FnOnce(&mut Chosen)) -> Reported<()> {
        {
            let _turn = self.turn();
            let mut chosen = self.read()?;
            change(&mut chosen);
            if chosen.len() > MAX_COMMANDS {
                return Err("too many commands have keys of their own".to_owned());
            }
            let json = serde_json::to_vec_pretty(&chosen).map_err(|error| error.to_string())?;
            save_private(&self.path, &json).map_err(|error| error.to_string())?;
        }
        self.watchers.tell();
        Ok(())
    }

    fn read(&self) -> Reported<Chosen> {
        match fs::read(&self.path) {
            Ok(json) => serde_json::from_slice(&json).or_else(|_| {
                warn!("damaged keybindings set aside");
                let aside = self.path.with_added_extension("damaged");
                fs::rename(&self.path, aside).map_err(|error| error.to_string())?;
                Ok(Chosen::new())
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Chosen::new()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `core.undo` or `<plugin id>.<name>`.
fn is_command(id: &str) -> bool {
    let is_part = |part: &str| {
        let mut bytes = part.bytes();
        !part.is_empty() && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    id.len() <= MAX_COMMAND_BYTES && id.contains('.') && id.split('.').all(is_part)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn keys(text: &str) -> Option<Keys> {
        Some(text.to_owned().try_into().unwrap())
    }

    #[test]
    fn chosen_keys_survive_a_restart_until_they_are_reset() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Keybindings::new(dir.path());
        let (tell, told) = mpsc::channel();
        bindings.watch("test", move || tell.send(()).unwrap());
        assert!(bindings.chosen().unwrap().is_empty());
        bindings.choose("core.undo".into(), keys("Mod+U")).unwrap();
        bindings
            .choose("viiiv.subtitle.export".into(), None)
            .unwrap();
        assert_eq!(told.try_iter().count(), 2);

        let bindings = Keybindings::new(dir.path());
        let chosen = bindings.chosen().unwrap();
        assert_eq!(chosen["core.undo"], keys("Mod+U"));
        assert_eq!(chosen["viiiv.subtitle.export"], None);
        bindings.reset("core.undo").unwrap();
        assert_eq!(bindings.chosen().unwrap().len(), 1);
        bindings.reset_all().unwrap();
        assert!(bindings.chosen().unwrap().is_empty());
    }

    #[test]
    fn only_ids_of_commands_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Keybindings::new(dir.path());
        for id in ["", "undo", "core.", ".undo", "core undo.x", "a..b", "あ.b"] {
            assert!(bindings.choose(id.into(), None).is_err(), "{id}");
        }
        let long = format!("a.{}", "b".repeat(MAX_COMMAND_BYTES));
        assert!(bindings.choose(long, None).is_err());
        assert!(!dir.path().join("keybindings.json").exists());
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Keybindings::new(dir.path());
        let damaged = r#"{"core.undo":"mod+z"}"#;
        fs::write(dir.path().join("keybindings.json"), damaged).unwrap();
        assert!(bindings.chosen().unwrap().is_empty());
        let aside = dir.path().join("keybindings.json.damaged");
        assert_eq!(fs::read_to_string(aside).unwrap(), damaged);
    }
}
