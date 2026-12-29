use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tracing::warn;
use viiiv_plugin_host::Keys;

use crate::desk::{Reported, Watchers};
use crate::private::save_private;

/// More than `MAX_COMMANDS` need.
const MAX_BYTES: u64 = 1 << 20;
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
        let mut json = Vec::new();
        let read =
            File::open(&self.path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut json));
        match read {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Chosen::new()),
            Err(error) => return Err(error.to_string()),
        }
        let is_whole = json.len() as u64 <= MAX_BYTES;
        let entries = is_whole.then(|| serde_json::from_slice(&json).ok());
        let Some(entries): Option<BTreeMap<String, Value>> = entries.flatten() else {
            warn!("damaged keybindings set aside");
            let aside = self.path.with_added_extension("damaged");
            fs::rename(&self.path, aside).map_err(|error| error.to_string())?;
            return Ok(Chosen::new());
        };
        let count = entries.len();
        let entries = entries.into_iter().filter(|(id, _)| is_command(id));
        let valid = entries.filter_map(|(id, keys)| Some((id, serde_json::from_value(keys).ok()?)));
        let chosen: Chosen = valid.collect();
        if chosen.len() < count {
            warn!(
                skipped = count - chosen.len(),
                "invalid keybindings skipped"
            );
        }
        Ok(chosen)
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
    fn one_invalid_entry_does_not_cost_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Keybindings::new(dir.path());
        let path = dir.path().join("keybindings.json");
        let json =
            r#"{"core.undo":"Mod+U","core.redo":"mod+z","editor.find":7,"undo":null,"a.b":null}"#;
        fs::write(&path, json).unwrap();
        let chosen = bindings.chosen().unwrap();
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen["core.undo"], keys("Mod+U"));
        assert_eq!(chosen["a.b"], None);
        assert_eq!(fs::read_to_string(path).unwrap(), json);
    }

    #[test]
    fn a_file_that_is_damaged_or_too_large_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let bindings = Keybindings::new(dir.path());
        let path = dir.path().join("keybindings.json");
        let spaces = " ".repeat(usize::try_from(MAX_BYTES).unwrap());
        for damaged in ["{", "[]", &format!("{{}}{spaces}")] {
            fs::write(&path, damaged).unwrap();
            assert!(bindings.chosen().unwrap().is_empty());
            assert!(!path.exists());
            let aside = dir.path().join("keybindings.json.damaged");
            assert_eq!(fs::read_to_string(aside).unwrap(), damaged);
        }
    }
}
