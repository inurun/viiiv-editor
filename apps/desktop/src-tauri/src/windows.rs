use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};
use viiiv_core::{ClientId, RowId};
use viiiv_host::{
    Change, Desk, Person, Place, ProjectId, Reported, Role, ScriptId, ScriptKey, Seat,
};

use crate::joined::{Joined, JoinedHost};
use crate::texts;

/// The window that `tauri.conf.json` opens. It shows the default project.
const MAIN: &str = "main";
const PROJECT: &str = "project-";
const JOINED: &str = "joined-";
/// All that the page of a joined Host may ask of this PC, since it works on what another PC sends.
/// The account page is the same for everybody, so nothing from there leads to another one.
const OF_JOINED: [&str; 6] = [
    "subject",
    "joined_paired",
    "joined_opened",
    "open_account_page",
    "keybindings",
    "watch_keybindings",
];
/// What the others at a script call this PC.
const NAME: &str = "PC";

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(crate) enum Subject {
    Project { id: ProjectId },
    Joined { host: Box<JoinedHost> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum News {
    Content,
    People,
}

/// The label belongs to this process, so the page in a window cannot choose another project.
pub(crate) fn project_of(label: &str) -> Reported<ProjectId> {
    if label == MAIN {
        return Ok(ProjectId::default());
    }
    let id = label.strip_prefix(PROJECT);
    let id = id.ok_or_else(texts::no_own_project)?;
    id.to_owned().try_into()
}

pub(crate) fn project_label(project: &ProjectId) -> String {
    if *project == ProjectId::default() {
        MAIN.to_owned()
    } else {
        format!("{PROJECT}{}", project.as_str())
    }
}

pub(crate) fn joined_label(id: &str) -> Reported<String> {
    let is_id = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
    if !is_id {
        return Err(texts::not_a_host_id());
    }
    Ok(format!("{JOINED}{id}"))
}

pub(crate) fn joined_id(label: &str) -> Reported<&str> {
    let id = label.strip_prefix(JOINED);
    id.ok_or_else(texts::no_joined_host)
}

pub(crate) fn may_call(label: &str, command: &str) -> bool {
    joined_id(label).is_err() || OF_JOINED.contains(&command)
}

pub(crate) fn subject(label: &str, hosts: &Joined) -> Reported<Subject> {
    match joined_id(label) {
        Ok(id) => hosts.find(id).map(|host| Subject::Joined {
            host: Box::new(host),
        }),
        Err(_) => project_of(label).map(|id| Subject::Project { id }),
    }
}

pub(crate) fn author(label: &str) -> ClientId {
    format!("desktop/{label}").into()
}

/// Shows the window that is already there, or opens it.
pub(crate) fn open<R: Runtime>(app: &AppHandle<R>, label: &str, title: &str) -> Reported<()> {
    let opened = match app.get_webview_window(label) {
        Some(window) => window.unminimize().and_then(|()| window.set_focus()),
        None => WebviewWindowBuilder::new(app, label, WebviewUrl::default())
            .title(title)
            .inner_size(1000.0, 600.0)
            // WebView2 would reload the page on Ctrl+R, and lose what is being typed.
            .browser_accelerator_keys(false)
            .build()
            .map(|_| ()),
    };
    opened.map_err(|error| texts::failed(&error.to_string()))
}

pub(crate) fn close<R: Runtime>(app: &AppHandle<R>, label: &str) -> Reported<()> {
    let window = app.get_webview_window(label);
    let closed = window.map_or(Ok(()), |window| window.destroy());
    closed.map_err(|error| texts::failed(&error.to_string()))
}

/// Keeps the titles of the windows, since a device may rename a project too.
pub(crate) fn follow_names<R: Runtime>(app: &AppHandle<R>, desk: &Arc<Desk>) {
    let (app, watched) = (app.clone(), Arc::downgrade(desk));
    desk.watch_projects("titles", move || {
        let (app, desk) = (app.clone(), watched.clone());
        // A watcher must not wait for the desk.
        std::thread::spawn(move || {
            let projects = desk.upgrade().and_then(|desk| desk.projects().ok());
            for project in projects.into_iter().flatten() {
                let label = project_label(&project.id);
                // The main window has the name of the app.
                if let Some(window) = app.get_webview_window(&label).filter(|_| label != MAIN) {
                    let _ = window.set_title(&project.name.to_string());
                }
            }
        });
    });
}

pub(crate) fn reload<R: Runtime>(app: &AppHandle<R>, label: &str) -> Reported<()> {
    let window = app.get_webview_window(label);
    let reloaded = window.map_or(Ok(()), |window| window.eval("location.reload()"));
    reloaded.map_err(|error| texts::failed(&error.to_string()))
}

/// Where each window is, by its label.
#[derive(Default)]
pub(crate) struct Windows(Mutex<HashMap<String, Place>>);

impl Windows {
    pub(crate) fn sit(
        &self,
        label: &str,
        desk: &Arc<Desk>,
        script: ScriptId,
        changed: impl Fn(News) + Send + 'static,
    ) -> Reported<()> {
        let project = project_of(label)?;
        let seat = desk.seat(&ScriptKey { project, script })?;
        let me = author(label);
        let place = seat.join(label, 0, NAME, Role::Owner, move |change| match change {
            Change::Content { by } if *by == Some(&me) => {}
            Change::Content { .. } => changed(News::Content),
            Change::People => changed(News::People),
        });
        let before = self.places().insert(label.to_owned(), place);
        drop(before);
        Ok(())
    }

    /// What was typed before the window went on still belongs to the script that it was typed in.
    pub(crate) fn seat(&self, label: &str, desk: &Arc<Desk>, script: ScriptId) -> Reported<Seat> {
        let here = self.at(label, &script, |place| place.seat().clone());
        here.map_or_else(
            || {
                let project = project_of(label)?;
                desk.seat(&ScriptKey { project, script })
            },
            Ok,
        )
    }

    pub(crate) fn people(&self, label: &str, script: &ScriptId) -> Vec<Person> {
        let others = self.at(label, script, Place::others);
        others.unwrap_or_default()
    }

    pub(crate) fn select(&self, label: &str, script: &ScriptId, row: Option<RowId>) {
        self.at(label, script, |place| place.select(row));
    }

    pub(crate) fn leave(&self, label: &str) {
        let place = self.places().remove(label);
        drop(place);
    }

    fn at<T>(&self, label: &str, script: &ScriptId, run: impl FnOnce(&Place) -> T) -> Option<T> {
        let places = self.places();
        let place = places.get(label);
        let here = place.filter(|place| place.seat().key().script == *script);
        here.map(run)
    }

    fn places(&self) -> MutexGuard<'_, HashMap<String, Place>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use viiiv_core::Kind;

    use super::*;

    #[test]
    fn a_label_leads_to_one_project_and_nowhere_else() {
        let id = ProjectId::try_from("abc".to_owned()).unwrap();
        for project in [ProjectId::default(), id] {
            assert_eq!(project_of(&project_label(&project)).unwrap(), project);
        }
        for label in ["joined-abc", "project-", "project-../a", "other"] {
            assert!(project_of(label).is_err(), "{label}");
        }
        assert!(joined_label("../a").is_err());
        assert!(joined_label("").is_err());
    }

    #[test]
    fn the_first_window_leaves_no_keys_to_the_browser() {
        let config = include_str!("../tauri.conf.json");
        let config: serde_json::Value = serde_json::from_str(config).unwrap();
        for window in config["app"]["windows"].as_array().unwrap() {
            assert_eq!(window["browserAcceleratorKeys"], false);
        }
    }

    #[test]
    fn the_window_of_a_joined_host_manages_nothing_on_this_pc() {
        let joined = joined_label("abc").unwrap();
        for command in [
            "remote",
            "rename_project",
            "rename_script",
            "delete_script",
            "assets",
            "asset",
            "open_project_folder",
            "open_exports_folder",
            "voices",
            "heard",
            "update_voices",
            "stop_voices",
            "offer_pairing",
            "sideload_plugin",
            "join_host",
            "account",
            "start_sign_in",
            "finish_sign_in",
            "choose_keys",
            "reset_keys",
            "reset_all_keys",
        ] {
            assert!(!may_call(&joined, command), "{command}");
            assert!(may_call(MAIN, command) && may_call("project-a", command));
        }
        assert!(OF_JOINED.iter().all(|command| may_call(&joined, command)));
    }

    #[test]
    fn windows_work_apart_and_hear_only_of_others() {
        let dir = tempfile::tempdir().unwrap();
        let desk = Arc::new(Desk::new(dir.path().to_owned()));
        let project = desk.create_project("another").unwrap();
        let windows = Windows::default();
        let label = project_label(&project);
        let (tell, news) = mpsc::channel();
        for label in [MAIN, &label] {
            let tell = tell.clone();
            let changed = move |news| tell.send(news).unwrap();
            windows
                .sit(label, &desk, ScriptId::default(), changed)
                .unwrap();
        }
        let seat = |label: &str| windows.seat(label, &desk, ScriptId::default()).unwrap();
        let insert = |label: &str, by: &ClientId| {
            let edit =
                |session: &mut viiiv_host::Session| session.insert(by, None, Kind::Line, "a");
            seat(label).edit(by, edit).unwrap();
        };
        assert!(news.try_iter().all(|news| news == News::People));
        insert(MAIN, &author(MAIN));
        assert_eq!(news.try_iter().count(), 0);
        insert(MAIN, &"device".to_owned().into());
        assert_eq!(news.try_iter().collect::<Vec<_>>(), [News::Content]);
        let total = |label| seat(label).with(|session| session.window(0, 0).total);
        assert_eq!((total(MAIN).unwrap(), total(&label).unwrap()), (2, 0));

        let phone = seat(&label).join("phone", 0, "phone", Role::Guest, |_| ());
        phone.select(None);
        assert!(news.try_iter().all(|news| news == News::People));
        assert_eq!(windows.people(&label, &ScriptId::default()).len(), 1);
        assert_eq!(windows.people(MAIN, &ScriptId::default()), []);
        windows.leave(&label);
        assert_eq!(phone.others(), []);
    }
}
