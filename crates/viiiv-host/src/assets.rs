use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use viiiv_plugin_host::is_portable_name;

use crate::desk::Reported;

/// What the Host and its plugins make, at the top of a project.
const INTERNAL: [&str; 3] = ["scripts", "artifacts", "exports"];
const AUDIO: [&str; 9] = [
    "aac", "aif", "aiff", "flac", "m4a", "mp3", "oga", "ogg", "wav",
];
const IMAGES: [&str; 8] = ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"];
const VIDEO: [&str; 5] = ["m4v", "mkv", "mov", "mp4", "webm"];

const MAX_ASSETS: usize = 5_000;
/// A registered folder can hold anything, such as a whole disk.
const MAX_VISITED: usize = 50_000;
const MAX_DEPTH: usize = 16;
/// The screen gets a file as a whole.
const MAX_SHOWN_BYTES: u64 = 256 << 20;

const NO_ASSET: &str = "this file does not exist";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Media {
    Audio,
    Image,
    Video,
}

impl Media {
    fn of(file: &Path) -> Option<Self> {
        let extension = file.extension()?.to_str()?.to_ascii_lowercase();
        let is_in = |list: &[&str]| list.contains(&extension.as_str());
        match () {
            () if is_in(&AUDIO) => Some(Self::Audio),
            () if is_in(&IMAGES) => Some(Self::Image),
            () if is_in(&VIDEO) => Some(Self::Video),
            () => None,
        }
    }
}

/// A file that a person has put into a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    /// Seen from the project, with `/` between the folders.
    path: String,
    media: Media,
    bytes: u64,
    edited_ms: Option<u64>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assets {
    files: Vec<Asset>,
    /// There is more in the project than was looked at.
    is_cut: bool,
}

/// Neither hidden files nor what the Host and the plugins make count.
/// Windows finds a folder also with a dot or a space after its name, which is no name of its own.
fn is_open(name: &str, is_top: bool) -> bool {
    let is_internal = || INTERNAL.iter().any(|own| own.eq_ignore_ascii_case(name));
    is_portable_name(name) && !name.starts_with('.') && !(is_top && is_internal())
}

/// Whether the folder has an entry of exactly this name. Windows finds it also under a short one, such as `SCRIPT~1`.
fn has_entry(folder: &Path, name: &str) -> bool {
    let mut entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.any(|entry| entry.file_name() == name)
}

/// Follows no link, since it can lead out of the project. A folder that cannot be read is left out.
pub(crate) fn list(root: &Path) -> Assets {
    let mut found = Assets::default();
    let mut folders = vec![(root.to_owned(), String::new(), 0)];
    let mut visited = 0;
    while let Some((folder, prefix, depth)) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            visited += 1;
            if visited > MAX_VISITED || found.files.len() == MAX_ASSETS {
                found.is_cut = true;
                folders.clear();
                break;
            }
            let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else {
                continue;
            };
            if !is_open(&name, depth == 0) {
                continue;
            }
            let path = format!("{prefix}{name}");
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    folders.push((entry.path(), format!("{path}/"), depth + 1));
                } else {
                    found.is_cut = true;
                }
            } else if kind.is_file()
                && let Some(media) = Media::of(Path::new(&name))
                && let Ok(metadata) = entry.metadata()
            {
                let edited = metadata.modified().ok();
                found.files.push(Asset {
                    path,
                    media,
                    bytes: metadata.len(),
                    edited_ms: edited.and_then(millis),
                });
            }
        }
    }
    found.files.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The full path of a file that `list` can show. Every other path gets the same answer.
pub(crate) fn find(root: &Path, path: &str) -> Reported<PathBuf> {
    let file = locate(root, path).ok_or(NO_ASSET)?;
    let bytes = file.metadata().map_err(|error| error.to_string())?.len();
    if bytes > MAX_SHOWN_BYTES {
        return Err("this file is too large to show here".to_owned());
    }
    Ok(file)
}

fn locate(root: &Path, path: &str) -> Option<PathBuf> {
    let parts = Path::new(path).components();
    let names = parts.map(|part| match part {
        Component::Normal(name) => name.to_str(),
        // Up, or to another root or drive.
        _ => None,
    });
    let names: Vec<_> = names.collect::<Option<_>>()?;
    let (last, folders) = names.split_last()?;
    if !has_entry(root, names.first()?) {
        return None;
    }
    let mut full = root.to_owned();
    for (at, name) in folders.iter().enumerate() {
        full.push(name);
        let is_folder = |full: &Path| is_kind(full, fs::FileType::is_dir);
        if !is_open(name, at == 0) || !is_folder(&full) {
            return None;
        }
    }
    full.push(last);
    let is_shown = is_open(last, folders.is_empty()) && Media::of(&full).is_some();
    (is_shown && is_kind(&full, fs::FileType::is_file)).then_some(full)
}

/// A link is neither a folder nor a file here.
fn is_kind(path: &Path, is_it: impl Fn(&fs::FileType) -> bool) -> bool {
    let found = path.symlink_metadata();
    found.is_ok_and(|found| is_it(&found.file_type()))
}

pub(crate) fn millis(time: SystemTime) -> Option<u64> {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    since.as_millis().try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, path: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "sound").unwrap();
    }

    fn paths(root: &Path) -> Vec<String> {
        let files = list(root).files.into_iter();
        files.map(|asset| asset.path).collect()
    }

    #[test]
    fn only_media_that_a_person_has_put_there_is_listed_and_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let shown = [
            "BGM.MP3",
            "assets/faces/ずんだ.png",
            "assets/scripts/a.wav",
            "clip.mp4",
        ];
        let hidden = [
            "scripts/default/a.wav",
            "Artifacts/plugin/a.wav",
            "exports/all.wav",
            ".git/a.png",
            "assets/.hidden.png",
            "notes.txt",
            "wav",
            "aux/a.wav",
            #[cfg(unix)]
            "exports./all.wav",
            #[cfg(unix)]
            "assets/a.wav ",
        ];
        for path in shown.iter().chain(&hidden) {
            put(root, path);
        }
        assert_eq!(paths(root), shown);
        let asset = &list(root).files[1];
        assert_eq!((asset.media, asset.bytes), (Media::Image, 5));
        assert!(asset.edited_ms.is_some());
        for path in shown {
            assert_eq!(find(root, path).unwrap(), root.join(path));
        }
        for path in ["exports /all.wav", "SCRIPT~1/default/a.wav", "CLIP.mp4"] {
            assert_eq!(find(root, path), Err(NO_ASSET.to_owned()), "{path}");
        }
        for path in hidden {
            assert_eq!(find(root, path), Err(NO_ASSET.to_owned()), "{path}");
        }
    }

    #[test]
    fn no_path_leads_out_of_the_project() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "secret.wav");
        put(dir.path(), "project/a/b.wav");
        let root = dir.path().join("project");
        let full = dir.path().join("secret.wav");
        for path in [
            "",
            "/",
            "../secret.wav",
            "a/../../secret.wav",
            "a/../a/b.wav",
            "./../secret.wav",
            "a",
            "a/b.wav/c.wav",
            full.to_str().unwrap(),
        ] {
            assert_eq!(find(&root, path), Err(NO_ASSET.to_owned()), "{path:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&full, root.join("file.wav")).unwrap();
            symlink(dir.path(), root.join("folder")).unwrap();
            for path in ["file.wav", "folder/secret.wav"] {
                assert_eq!(find(&root, path), Err(NO_ASSET.to_owned()), "{path:?}");
            }
        }
        assert_eq!(paths(&root), ["a/b.wav"]);
    }

    #[test]
    fn a_file_that_is_too_large_is_listed_but_not_shown() {
        let dir = tempfile::tempdir().unwrap();
        let file = fs::File::create(dir.path().join("long.wav")).unwrap();
        file.set_len(MAX_SHOWN_BYTES + 1).unwrap();
        assert_eq!(paths(dir.path()), ["long.wav"]);
        assert!(find(dir.path(), "long.wav").is_err());
    }
}
