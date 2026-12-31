use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::manifest::{Folder, PluginId};

/// What a server or a program may give for one file.
pub(crate) const MAX_SAVED_BYTES: u64 = 64 << 20;
pub(crate) const TEMPORARY: &str = "tmp";
const ARTIFACTS: &str = "artifacts";
const WINDOWS_DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// All paths must be absolute. `plugin_data` belongs to one plugin and holds no Persisted data.
#[derive(Clone, Debug)]
pub struct Folders {
    pub project: PathBuf,
    pub plugin_data: PathBuf,
    /// Programs start in new folders in here. No plugin may name a file in it or above it.
    pub work: PathBuf,
}

impl Folders {
    /// `scope` keeps artifacts of one plugin apart. No plugin id contains the `@` before it.
    pub(crate) fn place(&self, folder: Folder, plugin: &PluginId, scope: Option<&str>) -> Place {
        match folder {
            Folder::Artifacts => {
                let name = scoped(plugin.as_str(), scope);
                let inner = vec![ARTIFACTS.to_owned(), name];
                Place::new(self.project.clone(), inner)
            }
            Folder::PluginData => Place::new(self.plugin_data.clone(), Vec::new()),
        }
    }
}

pub(crate) fn scoped(name: &str, scope: Option<&str>) -> String {
    scope.map_or_else(|| name.to_owned(), |scope| format!("{name}@{scope}"))
}

/// The only folder that a plugin may name files in. `inner` leads there from `root`.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    root: PathBuf,
    inner: Vec<String>,
}

impl Place {
    pub(crate) fn new(root: PathBuf, inner: Vec<String>) -> Self {
        Self { root, inner }
    }

    pub(crate) fn create(&self) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.root)?;
        let mut folder = self.root.clone();
        for name in &self.inner {
            folder.push(name);
            match fs::create_dir(&folder) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
                _ => {}
            }
            refuse_link(&folder)?;
        }
        Ok(folder)
    }

    pub(crate) fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let file = resolve(&self.create()?, path)?;
        file.parent().map_or(Ok(()), fs::create_dir_all)?;
        replace(&file, &[bytes])
    }

    /// The file at `path`, if it is made.
    pub(crate) fn find(&self, path: &str) -> io::Result<Option<PathBuf>> {
        // Joining an absolute or UNC path would leave the folder, and even looking at one can reach a server.
        if !is_inner_path(path) {
            let reason = format!("{path:?} is not a path inside the folder");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
        }
        let mut folder = self.root.clone();
        for name in &self.inner {
            folder.push(name);
            if !folder.try_exists()? {
                return Ok(None);
            }
            refuse_link(&folder)?;
        }
        if !folder.try_exists()? {
            return Ok(None);
        }
        Ok(Some(resolve(&folder, path)?).filter(|file| is_made(file)))
    }
}

/// An empty file is what a failed program or disk leaves behind.
pub(crate) fn is_made(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
}

/// A link could make Persisted data look like a folder of the plugin.
fn refuse_link(folder: &Path) -> io::Result<()> {
    if folder.symlink_metadata()?.is_dir() {
        return Ok(());
    }
    // Devices see this too, so it names no path of the PC.
    let name = folder.file_name().unwrap_or_default();
    let reason = format!("{} is not a folder", name.display());
    Err(io::Error::new(io::ErrorKind::NotADirectory, reason))
}

pub(crate) fn is_inner_path(path: &str) -> bool {
    path.split('/').all(is_portable_name)
}

/// Whether every platform takes `name` as one ordinary file name.
pub fn is_portable_name(name: &str) -> bool {
    let is_forbidden = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    let mut number = port.unwrap_or_default().chars();
    let is_port = matches!(
        (number.next(), number.next()),
        (Some('1'..='9' | '¹' | '²' | '³'), None)
    );
    !name.is_empty()
        && !name.contains(is_forbidden)
        && !name.ends_with(['.', ' '])
        && !is_port
        && !WINDOWS_DEVICES.contains(&&*stem)
}

/// Refuses links that lead out of the folder. The path itself may not exist yet.
pub(crate) fn resolve(folder: &Path, path: &str) -> io::Result<PathBuf> {
    let full = folder.join(path);
    for ancestor in full.ancestors() {
        match ancestor.symlink_metadata() {
            Ok(_) if ancestor.canonicalize()?.starts_with(folder.canonicalize()?) => {
                return Ok(full);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Ok(_) => break,
            Err(error) => return Err(error),
        }
    }
    let reason = format!("{path:?} leads out of the folder");
    Err(io::Error::new(io::ErrorKind::PermissionDenied, reason))
}

/// Readers see either the old or the complete new file, even after a power loss.
pub(crate) fn replace(path: &Path, parts: &[&[u8]]) -> io::Result<()> {
    replace_with(path, parts, File::options())
}

/// The same for a file that only the user of this PC can read.
pub(crate) fn replace_private(path: &Path, parts: &[&[u8]]) -> io::Result<()> {
    #[cfg_attr(not(unix), allow(unused_mut, reason = "folders are private there"))]
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    replace_with(path, parts, options)
}

fn replace_with(path: &Path, parts: &[&[u8]], mut options: OpenOptions) -> io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let temporary =
        path.with_added_extension(format!("{}-{count}.{TEMPORARY}", std::process::id()));
    let mut write = || {
        let mut file = options
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)?;
        parts.iter().try_for_each(|part| file.write_all(part))?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_folder() {
        for path in ["a/b.wav", "声/1 (2).wav", "console", "com", "com10", "lpt0"] {
            assert!(is_inner_path(path), "{path}");
        }
        for path in [
            "",
            "/",
            "/etc/passwd",
            "..",
            "../a",
            "a/../../b",
            "a//b",
            ".",
            "a/.",
            "C:/a",
            "a\\..\\b",
            "a:stream",
            ".. /a",
            "a\0",
        ] {
            assert!(!is_inner_path(path), "{path:?}");
        }
    }

    #[test]
    fn only_made_files_inside_the_folder_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let place = Place::new(root.clone(), Vec::new());
        assert_eq!(place.find("a.wav").unwrap(), None);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.wav"), "").unwrap();
        assert_eq!(place.find("a.wav").unwrap(), None);
        fs::write(root.join("a.wav"), "a").unwrap();
        assert_eq!(place.find("a.wav").unwrap(), Some(root.join("a.wav")));

        let absolute = root.join("a.wav");
        for path in [
            absolute.to_str().unwrap(),
            "../root/a.wav",
            r"\\server\share\a",
            "//server/a",
        ] {
            assert!(place.find(path).is_err(), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (inside, outside) = (dir.path().join("inside"), dir.path().join("outside"));
        for folder in [&inside, &outside] {
            fs::create_dir(folder).unwrap();
        }
        std::os::unix::fs::symlink(&outside, inside.join("link")).unwrap();
        std::os::unix::fs::symlink("missing", inside.join("dangling")).unwrap();
        assert!(resolve(&inside, "new/voice.wav").is_ok());
        for path in ["link", "link/voice.wav", "dangling"] {
            assert!(resolve(&inside, path).is_err(), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn persisted_data_cannot_pose_as_artifacts() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("scripts");
        fs::create_dir(&script).unwrap();
        let artifacts = dir.path().join(ARTIFACTS);
        let inner = [ARTIFACTS.to_owned(), "plugin".to_owned()];
        let place = Place::new(dir.path().to_owned(), inner.into());
        std::os::unix::fs::symlink(&script, &artifacts).unwrap();
        assert!(place.find("script.jsonl").is_err());
        assert!(place.create().is_err());
        assert_eq!(fs::read_dir(&script).unwrap().count(), 0);

        fs::remove_file(&artifacts).unwrap();
        let folder = place.create().unwrap();
        assert_eq!(folder, artifacts.join("plugin"));
        fs::remove_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&script, &folder).unwrap();
        assert!(place.create().is_err());
    }
}
