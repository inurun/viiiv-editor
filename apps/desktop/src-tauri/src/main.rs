#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod gate;
mod joined;
mod log;
mod texts;
mod update;
mod windows;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{Channel, Invoke, Response};
use tauri::{AppHandle, Manager, RunEvent, State, WebviewWindow, WindowEvent};
use viiiv_core::{Edit, FieldEdit, Kind, RowId, Time, Ver};
use viiiv_host::{
    Account, AccountView, App, Assets, Chosen, Claim, Desk, ExportView, Heard, Keybindings, Match,
    NotesPage, NotesQuery, Panel, Permit, Person, Preview, ProjectId, ProjectView, Reported,
    ScriptId, ScriptKey, ScriptText, ScriptView, Servers, SlotsChange, Store, VoicesView, Window,
};
use viiiv_plugin_host::{
    Capability, Event, Keys, Login, Origin, PluginId, SlotValue, Surface, Text, View, WasmHash,
};
use viiiv_remote::{Grant, OFFICIAL_RELAY, Remote, RemoteView};

use crate::gate::Gate;
use crate::joined::{Joined, JoinedHost, JoinedName};
use crate::windows::{News, Subject, Windows, author};

type Managed<'a> = State<'a, Arc<Desk>>;
type Connected<'a> = State<'a, Arc<Remote>>;
type SignedIn<'a> = State<'a, Arc<Account>>;
type Hosts<'a> = State<'a, Joined>;
type Here<'a> = State<'a, Windows>;

/// What this window is for. Only the window of a joined Host learns the key for it.
#[tauri::command(async)]
fn subject(window: WebviewWindow, desk: Managed, hosts: Hosts) -> Reported<Subject> {
    let subject = windows::subject(window.label(), &hosts)?;
    if let Subject::Project { id } = &subject {
        // The window works without it.
        let _ = desk.project_opened(id);
    }
    Ok(subject)
}

#[tauri::command(async)]
fn projects(desk: Managed) -> Reported<Vec<ProjectView>> {
    desk.projects()
}

#[tauri::command(async)]
fn watch_projects(window: WebviewWindow, desk: Managed, changed: Channel<()>) {
    desk.watch_projects(window.label(), move || {
        let _ = changed.send(());
    });
}

#[tauri::command(async)]
fn create_project(desk: Managed, name: String) -> Reported<ProjectId> {
    desk.create_project(&name)
}

#[tauri::command(async)]
fn register_project(desk: Managed, path: String, can_make: bool) -> Reported<ProjectId> {
    desk.register_project(&path, can_make)
}

#[tauri::command(async)]
fn relocate_project(desk: Managed, project: ProjectId, path: String) -> Reported<()> {
    desk.relocate_project(&project, &path)
}

#[tauri::command(async)]
fn rename_project(desk: Managed, project: ProjectId, name: String) -> Reported<()> {
    desk.rename_project(&project, &name)
}

/// What the scripts of the project of this window are about.
#[tauri::command(async)]
fn script_views(window: WebviewWindow, desk: Managed, query: String) -> Reported<Vec<ScriptView>> {
    desk.script_views(&windows::project_of(window.label())?, &query)
}

/// The files in the project of this window.
#[tauri::command(async)]
fn assets(window: WebviewWindow, desk: Managed) -> Reported<Assets> {
    desk.assets(&windows::project_of(window.label())?)
}

#[tauri::command(async)]
fn asset(window: WebviewWindow, desk: Managed, path: String) -> Reported<Response> {
    let file = desk.asset(&windows::project_of(window.label())?, &path)?;
    let bytes = fs::read(file).map_err(Text::from)?;
    Ok(Response::new(bytes))
}

/// Shows it in the file manager of this PC, where a person can add files.
#[tauri::command(async)]
fn open_project_folder(window: WebviewWindow, desk: Managed) -> Reported<()> {
    let folder = desk.project_folder(&windows::project_of(window.label())?)?;
    if !folder.is_dir() {
        return Err(texts::no_project_folder());
    }
    browser::open(&folder).map_err(Text::from)
}

/// The folder and none of its files, whose names a plugin chooses.
#[tauri::command(async)]
fn open_exports_folder(window: WebviewWindow, desk: Managed) -> Reported<()> {
    let folder = desk.project_folder(&windows::project_of(window.label())?)?;
    let folder = folder.join("exports");
    // A link would lead out of the Project.
    let is_folder = folder.symlink_metadata().is_ok_and(|it| it.is_dir());
    if !is_folder {
        return Err(texts::no_export());
    }
    browser::open(&folder).map_err(Text::from)
}

#[tauri::command(async)]
fn unregister_project(app: AppHandle, desk: Managed, project: ProjectId) -> Reported<()> {
    desk.unregister_project(&project)?;
    windows::close(&app, &windows::project_label(&project))
}

#[tauri::command(async)]
fn open_project(app: AppHandle, desk: Managed, project: ProjectId) -> Reported<()> {
    let projects = desk.projects()?;
    let found = projects.into_iter().find(|found| found.id == project);
    let found = found.ok_or_else(texts::no_project)?;
    windows::open(
        &app,
        &windows::project_label(&project),
        &found.name.to_string(),
    )
}

#[tauri::command(async)]
fn create_script(window: WebviewWindow, desk: Managed, script: ScriptId) -> Reported<()> {
    let project = windows::project_of(window.label())?;
    desk.create_script(project, script).map(|_| ())
}

/// Goes through what decides about devices, since they are allowed scripts by name.
#[tauri::command(async)]
fn rename_script(
    window: WebviewWindow,
    remote: Connected,
    script: ScriptId,
    to: ScriptId,
) -> Reported<()> {
    let project = windows::project_of(window.label())?;
    remote
        .rename_script(&ScriptKey { project, script }, to)
        .map(|_| ())
}

#[tauri::command(async)]
fn delete_script(window: WebviewWindow, remote: Connected, script: ScriptId) -> Reported<()> {
    let project = windows::project_of(window.label())?;
    remote.delete_script(&ScriptKey { project, script })
}

/// `changed` hears what others do there. The window already knows what it did itself.
#[tauri::command(async)]
fn open_script(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    changed: Channel<News>,
) -> Reported<()> {
    windows.sit(window.label(), &desk, script, move |news| {
        // Sending fails only while the window closes.
        let _ = changed.send(news);
    })
}

#[tauri::command(async)]
fn people(window: WebviewWindow, windows: Here, script: ScriptId) -> Vec<Person> {
    windows.people(window.label(), &script)
}

#[tauri::command(async)]
fn select_row(window: WebviewWindow, windows: Here, script: ScriptId, row: Option<RowId>) {
    windows.select(window.label(), &script, row);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    #[serde(flatten)]
    window: Window,
    /// Those of the asked rows that are not in the script anymore.
    gone: Vec<RowId>,
    can_undo: bool,
    can_redo: bool,
    export: Option<ExportView>,
}

#[tauri::command(async)]
fn window(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    start: usize,
    count: usize,
    held: Vec<RowId>,
) -> Reported<Shown> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let export = seat.last_export()?;
    seat.with(|session| Shown {
        export,
        window: session.window(start, count),
        gone: session.gone(&held),
        can_undo: session.script().can_undo(&author),
        can_redo: session.script().can_redo(&author),
    })
}

#[tauri::command(async)]
fn search(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    query: String,
) -> Reported<Vec<Match>> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.with(|session| session.search(&query))
}

#[tauri::command(async)]
fn outline(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
) -> Reported<Vec<Match>> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.with(|session| session.outline())
}

#[tauri::command(async)]
fn replace_text(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    query: String,
    replacement: String,
    base: Ver,
) -> Reported<usize> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| {
        session.replace(&author, &query, &replacement, base)
    })
}

/// The whole script as one text.
#[tauri::command(async)]
fn script_text(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
) -> Reported<ScriptText> {
    windows.seat(window.label(), &desk, script)?.text()
}

#[tauri::command(async)]
fn preview_text(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    text: String,
    base: Ver,
) -> Reported<Preview> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.preview_text(&text, base)
}

#[tauri::command(async)]
fn apply_text(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    text: String,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let applied = seat.apply_text(&author, &text, base, &Permit::always());
    applied.map(|_| ()).map_err(Text::from)
}

#[tauri::command(async)]
#[expect(
    clippy::too_many_arguments,
    reason = "a command gets every argument by its name"
)]
fn insert_rows(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    after: Option<RowId>,
    kind: Kind,
    texts: Vec<Box<str>>,
    like: Option<RowId>,
) -> Reported<RowId> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let speakers = seat.speaker_namespaces()?;
    seat.edit(&author, |session| {
        session.insert_like(&author, after, kind, texts, like, &speakers)
    })
}

#[tauri::command(async)]
fn duplicate_rows(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    ids: Vec<RowId>,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| {
        let copies = session.duplication(&ids)?;
        session.commit(&author, copies, base)
    })
}

#[tauri::command(async)]
fn move_rows(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    ids: Vec<RowId>,
    after: Option<RowId>,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| {
        let moved = session.moving(&ids, after)?;
        session.commit(&author, moved, base)
    })
}

#[tauri::command(async)]
fn merge_rows(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    ids: Vec<RowId>,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| {
        let merged = session.merging(&ids)?;
        session.commit(&author, merged, base)
    })
}

#[tauri::command(async)]
fn row_texts(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    ids: Vec<RowId>,
) -> Reported<Vec<Box<str>>> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.with(|session| session.texts(&ids))
}

#[tauri::command(async)]
fn delete_rows(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    ids: Vec<RowId>,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let edits = ids.into_iter().map(|id| Edit::Delete { id }).collect();
    seat.edit(&author, |session| session.commit(&author, edits, base))
}

fn set_field(
    window: &WebviewWindow,
    windows: &Windows,
    desk: &Arc<Desk>,
    script: ScriptId,
    edit: FieldEdit,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| {
        session.set_fields(&author, vec![edit], base)
    })
}

#[tauri::command(async)]
fn set_text(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    id: RowId,
    text: Box<str>,
    base: Ver,
) -> Reported<()> {
    let edit = FieldEdit::SetText { id, text };
    set_field(&window, &windows, &desk, script, edit, base)
}

#[tauri::command(async)]
fn set_time(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    id: RowId,
    time: Time,
    base: Ver,
) -> Reported<()> {
    let edit = FieldEdit::SetTime { id, time };
    set_field(&window, &windows, &desk, script, edit, base)
}

#[tauri::command(async)]
fn undo(window: WebviewWindow, windows: Here, desk: Managed, script: ScriptId) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| session.undo(&author))
}

#[tauri::command(async)]
fn redo(window: WebviewWindow, windows: Here, desk: Managed, script: ScriptId) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| session.redo(&author))
}

#[tauri::command(async)]
fn notes(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    query: NotesQuery,
) -> Reported<NotesPage> {
    windows.seat(window.label(), &desk, script)?.notes(&query)
}

#[tauri::command(async)]
fn accept_notes(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    chosen: Chosen,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    seat.edit(&author, |session| session.accept(&author, &chosen))
}

#[tauri::command(async)]
fn dismiss_notes(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    chosen: Chosen,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.edit(&author(window.label()), |session| session.dismiss(&chosen))
}

#[tauri::command(async)]
fn stop_check(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    plugin: PluginId,
) -> Reported<()> {
    windows
        .seat(window.label(), &desk, script)?
        .stop_check(&plugin)
}

#[tauri::command(async)]
fn flush(window: WebviewWindow, windows: Here, desk: Managed, script: ScriptId) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.with(|session| session.flush())?.map_err(Text::from)
}

#[tauri::command(async)]
fn panels(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    views: Vec<View>,
) -> Reported<Vec<Option<Panel>>> {
    let seat = windows.seat(window.label(), &desk, script)?;
    views.into_iter().map(|view| seat.panel(view)).collect()
}

#[tauri::command(async)]
#[expect(
    clippy::too_many_arguments,
    reason = "a command gets every argument by its name"
)]
fn plugin_action(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    plugin: PluginId,
    view: View,
    action: String,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let event = Event::Action { view, action };
    seat.send(&author, base, &plugin, view, event, Permit::always())
}

#[tauri::command(async)]
#[expect(
    clippy::too_many_arguments,
    reason = "a command gets every argument by its name"
)]
fn plugin_slot(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    plugin: PluginId,
    view: View,
    slot: String,
    value: SlotValue,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let event = Event::SlotChanged { view, slot, value };
    seat.send(&author, base, &plugin, view, event, Permit::always())
}

/// Sets the same slot of every row.
#[tauri::command(async)]
#[expect(
    clippy::too_many_arguments,
    reason = "a command gets every argument by its name"
)]
fn plugin_slots(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    plugin: PluginId,
    surface: Surface,
    rows: Vec<RowId>,
    slot: String,
    value: SlotValue,
    base: Ver,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let author = author(window.label());
    let change = SlotsChange {
        surface,
        rows,
        slot,
        value,
    };
    seat.send_slots(&author, base, &plugin, change, Permit::always())
}

#[tauri::command(async)]
fn artifact(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    plugin: PluginId,
    path: String,
) -> Reported<Response> {
    let seat = windows.seat(window.label(), &desk, script)?;
    let artifact = fs::read(seat.artifact(&plugin, &path)?);
    artifact.map(Response::new).map_err(Text::from)
}

#[tauri::command(async)]
fn voices(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
) -> Reported<VoicesView> {
    windows.seat(window.label(), &desk, script)?.voices()
}

#[tauri::command(async)]
fn update_voices(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
) -> Reported<()> {
    let seat = windows.seat(window.label(), &desk, script)?;
    seat.update_voices(&author(window.label()), Permit::always())
}

#[tauri::command(async)]
fn stop_voices(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
) -> Reported<()> {
    windows.seat(window.label(), &desk, script)?.stop_voices()
}

#[tauri::command(async)]
fn heard(
    window: WebviewWindow,
    windows: Here,
    desk: Managed,
    script: ScriptId,
    row: Option<RowId>,
    ms: u64,
) -> Reported<Heard> {
    windows.seat(window.label(), &desk, script)?.heard(row, ms)
}

#[tauri::command(async)]
fn store(desk: Managed) -> Reported<Store> {
    desk.store()
}

#[tauri::command(async)]
fn watch_store(window: WebviewWindow, desk: Managed, changed: Channel<()>) {
    desk.watch_store(window.label(), move || {
        let _ = changed.send(());
    });
}

/// Downloads must not take the threads that answer the other commands.
async fn run(
    desk: Managed<'_>,
    run: impl FnOnce(&Desk) -> Reported<()> + Send + 'static,
) -> Reported<()> {
    let desk = desk.inner().clone();
    let done = spawn_blocking(move || run(&desk)).await;
    done.map_err(|error| texts::failed(&error.to_string()))?
}

#[tauri::command]
async fn refresh_store(desk: Managed<'_>) -> Reported<()> {
    run(desk, Desk::refresh_store).await
}

#[tauri::command]
async fn install_plugin(desk: Managed<'_>, plugin: PluginId, sha256: WasmHash) -> Reported<()> {
    run(desk, move |desk| {
        desk.install_plugin(&plugin, sha256, || true)
    })
    .await
}

#[tauri::command]
async fn sideload_plugin(desk: Managed<'_>, from: String) -> Reported<()> {
    run(desk, move |desk| desk.sideload_plugin(&from, || true)).await
}

#[tauri::command]
async fn update_app(desk: Managed<'_>, version: String) -> Reported<()> {
    run(desk, move |desk| desk.update_app(&version)).await
}

#[tauri::command(async)]
fn remove_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.remove_plugin(&plugin)
}

#[tauri::command(async)]
fn enable_plugin(desk: Managed, plugin: PluginId, is_enabled: bool) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.set_enabled(manifest, is_enabled)
    })
}

#[tauri::command(async)]
fn approve_plugin(desk: Managed, plugin: PluginId, shown: BTreeSet<Capability>) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.approve(manifest, &shown)
    })
}

#[tauri::command(async)]
fn revoke_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| settings.revoke(manifest))
}

#[tauri::command(async)]
fn set_origin(
    desk: Managed,
    plugin: PluginId,
    endpoint: String,
    origin: Option<String>,
) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        let origin = origin.map(Origin::try_from).transpose()?;
        settings.set_origin(manifest, &endpoint, origin)
    })
}

#[tauri::command(async)]
fn set_program(
    desk: Managed,
    plugin: PluginId,
    program: String,
    path: Option<String>,
) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.set_program(manifest, &program, path.as_deref())
    })
}

#[tauri::command(async)]
fn set_login(
    desk: Managed,
    plugin: PluginId,
    endpoint: String,
    login: Option<Login>,
) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        settings.set_login(manifest, &endpoint, login)
    })
}

#[tauri::command(async)]
fn reload_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.decide(&plugin, |_, _| Ok(()))
}

#[tauri::command(async)]
fn remote(remote: Connected) -> RemoteView {
    remote.view()
}

#[tauri::command(async)]
fn watch_remote(window: WebviewWindow, remote: Connected, changed: Channel<()>) {
    remote.watch(window.label(), move || {
        let _ = changed.send(());
    });
}

#[tauri::command(async)]
fn set_relay(remote: Connected, relay: Option<String>) -> Reported<()> {
    remote.set_relay(relay)
}

#[tauri::command(async)]
fn offer_pairing(remote: Connected, grant: Grant) -> Reported<()> {
    remote.offer(grant)
}

#[tauri::command(async)]
fn cancel_pairing(remote: Connected) {
    remote.cancel_offer();
}

#[tauri::command(async)]
fn revoke_device(remote: Connected, id: String) -> Reported<()> {
    remote.revoke(&id)
}

#[tauri::command(async)]
fn set_grant(remote: Connected, id: String, grant: Grant) -> Reported<()> {
    remote.set_grant(&id, &grant)
}

#[tauri::command(async)]
fn joined_hosts(hosts: Hosts) -> Reported<Vec<JoinedName>> {
    hosts.names()
}

/// Remembers the Host and opens its window, which pairs with it.
#[tauri::command(async)]
fn join_host(app: AppHandle, hosts: Hosts, host: JoinedHost) -> Reported<()> {
    let (label, name) = (windows::joined_label(&host.id)?, host.name.clone());
    hosts.save(host)?;
    // An open window still uses the keys from before.
    windows::reload(&app, &label)?;
    windows::open(&app, &label, &name)
}

/// The window has paired with its Host, so the code is not needed anymore.
#[tauri::command(async)]
fn joined_paired(window: WebviewWindow, hosts: Hosts, secret: String) -> Reported<()> {
    hosts.paired(windows::joined_id(window.label())?, &secret)
}

#[tauri::command(async)]
fn joined_opened(window: WebviewWindow, hosts: Hosts, last: ScriptKey) -> Reported<()> {
    hosts.opened(windows::joined_id(window.label())?, last)
}

#[tauri::command(async)]
fn open_joined(app: AppHandle, hosts: Hosts, id: String) -> Reported<()> {
    let host = hosts.find(&id)?;
    windows::open(&app, &windows::joined_label(&id)?, &host.name)
}

#[tauri::command(async)]
fn forget_joined(app: AppHandle, hosts: Hosts, id: String) -> Reported<()> {
    hosts.forget(&id)?;
    windows::close(&app, &windows::joined_label(&id)?)
}

#[tauri::command(async)]
fn account(account: SignedIn) -> AccountView {
    account.view()
}

#[tauri::command(async)]
fn watch_account(window: WebviewWindow, account: SignedIn, changed: Channel<()>) {
    account.watch(window.label(), move || {
        let _ = changed.send(());
    });
}

/// The window of a joined Host uses them too, but cannot change them.
#[tauri::command(async)]
fn keybindings(bindings: State<Keybindings>) -> Reported<BTreeMap<String, Option<Keys>>> {
    bindings.chosen()
}

#[tauri::command(async)]
fn watch_keybindings(window: WebviewWindow, bindings: State<Keybindings>, changed: Channel<()>) {
    bindings.watch(window.label(), move || {
        let _ = changed.send(());
    });
}

/// `keys` is null for a command that shall have none.
#[tauri::command(async)]
fn choose_keys(bindings: State<Keybindings>, command: String, keys: Option<Keys>) -> Reported<()> {
    bindings.choose(command, keys)
}

#[tauri::command(async)]
fn reset_keys(bindings: State<Keybindings>, command: String) -> Reported<()> {
    bindings.reset(&command)
}

#[tauri::command(async)]
fn reset_all_keys(bindings: State<Keybindings>) -> Reported<()> {
    bindings.reset_all()
}

/// The cloud must not take the threads that answer the other commands.
async fn ask(
    account: SignedIn<'_>,
    ask: impl FnOnce(&Arc<Account>) -> Reported<()> + Send + 'static,
) -> Reported<()> {
    let account = account.inner().clone();
    let done = spawn_blocking(move || ask(&account)).await;
    done.map_err(|error| texts::failed(&error.to_string()))?
}

#[tauri::command]
async fn start_sign_in(account: SignedIn<'_>) -> Reported<()> {
    ask(account, Account::start_sign_in).await
}

/// For a person who had to copy the URL, because the browser did not come back by itself.
#[tauri::command]
async fn finish_sign_in(account: SignedIn<'_>, url: String) -> Reported<()> {
    ask(account, move |account| account.finish_sign_in(&url)).await
}

#[tauri::command(async)]
fn cancel_sign_in(account: SignedIn) {
    account.cancel_sign_in();
}

#[tauri::command]
async fn refresh_account(account: SignedIn<'_>) -> Reported<()> {
    ask(account, |account| account.refresh()).await
}

#[tauri::command]
async fn sign_out(account: SignedIn<'_>) -> Reported<()> {
    ask(account, |account| account.sign_out()).await
}

#[tauri::command(async)]
fn open_account_page(account: SignedIn) -> Reported<()> {
    account.open_account_page()
}

/// A release asks only the official servers, because they get the tokens of the account.
fn server(name: &str, official: &str) -> String {
    let other = cfg!(debug_assertions).then(|| std::env::var(name).ok());
    other.flatten().unwrap_or_else(|| official.to_owned())
}

fn commands() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        subject,
        projects,
        watch_projects,
        create_project,
        register_project,
        relocate_project,
        script_views,
        rename_project,
        rename_script,
        delete_script,
        assets,
        asset,
        open_project_folder,
        open_exports_folder,
        unregister_project,
        open_project,
        create_script,
        open_script,
        people,
        select_row,
        window,
        search,
        outline,
        replace_text,
        script_text,
        preview_text,
        apply_text,
        insert_rows,
        duplicate_rows,
        merge_rows,
        move_rows,
        row_texts,
        delete_rows,
        set_text,
        set_time,
        undo,
        redo,
        notes,
        accept_notes,
        dismiss_notes,
        stop_check,
        flush,
        panels,
        plugin_action,
        plugin_slot,
        plugin_slots,
        artifact,
        voices,
        update_voices,
        stop_voices,
        heard,
        store,
        watch_store,
        refresh_store,
        install_plugin,
        sideload_plugin,
        remove_plugin,
        update_app,
        enable_plugin,
        approve_plugin,
        revoke_plugin,
        set_origin,
        set_program,
        set_login,
        reload_plugin,
        remote,
        watch_remote,
        set_relay,
        offer_pairing,
        cancel_pairing,
        revoke_device,
        set_grant,
        joined_hosts,
        join_host,
        joined_paired,
        joined_opened,
        open_joined,
        forget_joined,
        account,
        watch_account,
        start_sign_in,
        finish_sign_in,
        cancel_sign_in,
        refresh_account,
        sign_out,
        open_account_page,
        keybindings,
        watch_keybindings,
        choose_keys,
        reset_keys,
        reset_all_keys
    ]
}

/// Everything that touches the data of the app. No command of another process works on it meanwhile.
fn start(app: &AppHandle, dir: &Path, claim: Option<Claim>) -> Result<(), Box<dyn Error>> {
    let version = app.package_info().version.to_string();
    let updates = update::updates(app);
    let mut desk = Desk::new(dir.to_owned()).with_app(App::new(&version, updates));
    // A release must not follow them, because a catalog can make any plugin look official.
    if cfg!(debug_assertions)
        && let Ok(catalog) = std::env::var("VIIIV_CATALOG_URL")
    {
        let key = std::env::var("VIIIV_CATALOG_PUBKEY").unwrap_or_default();
        desk = desk.with_catalog(catalog, key);
    }
    let desk = Arc::new(desk);
    let servers = Servers {
        auth: &server("VIIIV_AUTH_URL", Servers::OFFICIAL.auth),
        api: &server("VIIIV_API_URL", Servers::OFFICIAL.api),
    };
    let account = Account::open(dir, servers, Box::new(|url: &str| browser::open(url)))?;
    desk.use_account(account.clone());
    let relay = server("VIIIV_RELAY_URL", OFFICIAL_RELAY);
    app.manage(Remote::start(desk.clone(), account.clone(), &relay, dir)?);
    windows::follow_names(app, &desk);
    viiiv_host::take_commands(&desk, dir.to_owned(), claim);
    app.manage(Joined::new(dir));
    app.manage(Keybindings::new(dir));
    app.manage(account);
    app.manage(desk);
    Ok(())
}

fn main() -> tauri::Result<()> {
    let commands = Arc::new(commands());
    let gate = Arc::new(Gate::<Invoke>::closed());
    let (waiting, answer) = (gate.clone(), commands.clone());
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let logging = log::start(&app.path().app_log_dir()?);
            if let Err(error) = logging {
                eprintln!("no log: {error}");
            }
            let version = app.package_info().version.to_string();
            tracing::info!(version, "app started");
            let dir = app.path().app_data_dir()?;
            app.manage(Windows::default());
            let app = app.handle().clone();
            // A command may work on the data for minutes, and the windows must not hang meanwhile.
            std::thread::spawn(move || {
                if let Err(error) = start(&app, &dir, Claim::wait(&dir)) {
                    tracing::error!(%error, "app not started");
                    eprintln!("not started: {error}");
                    app.exit(1);
                    return;
                }
                for invoke in waiting.open() {
                    answer(invoke);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::Destroyed) {
                window.state::<Windows>().leave(window.label());
            }
        })
        .invoke_handler(move |invoke| {
            let label = invoke.message.webview_ref().label();
            if windows::may_call(label, invoke.message.command()) {
                return gate.pass(invoke).is_none_or(|invoke| commands(invoke));
            }
            invoke.resolver.reject(texts::not_for_window());
            true
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(desk) = app.try_state::<Arc<Desk>>()
            {
                desk.stop_programs();
            }
        });
    Ok(())
}
