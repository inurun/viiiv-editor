#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desk;
mod session;
mod shelf;

use std::collections::BTreeSet;
use std::sync::Arc;

use tauri::ipc::{Channel, Response};
use tauri::{Manager, State};
use viiiv_core::{Kind, RowId};
use viiiv_plugin_host::{Capability, Event, Origin, PluginId, SlotValue};

use desk::{Desk, Panel, Reported};
use session::{Match, Session, Window};
use shelf::PluginView;

type Managed<'a> = State<'a, Arc<Desk>>;

fn edit<T>(desk: &Desk, run: impl FnOnce(&mut Session) -> viiiv_core::Result<T>) -> Reported<T> {
    desk.with(run)?.map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn open_script(desk: Managed, dir: String) -> Reported<()> {
    desk.open(&dir)
}

#[tauri::command(async)]
fn window(desk: Managed, start: usize, count: usize) -> Reported<Window> {
    desk.with(|session| session.window(start, count))
}

#[tauri::command(async)]
fn search(desk: Managed, query: String) -> Reported<Vec<Match>> {
    desk.with(|session| session.search(&query))
}

#[tauri::command(async)]
fn insert_row(desk: Managed, after: Option<RowId>, kind: Kind, text: String) -> Reported<RowId> {
    edit(&desk, |session| session.insert(after, kind, &text))
}

#[tauri::command(async)]
fn delete_row(desk: Managed, id: RowId) -> Reported<()> {
    edit(&desk, |session| session.delete(id))
}

#[tauri::command(async)]
fn set_text(desk: Managed, id: RowId, text: String) -> Reported<()> {
    edit(&desk, |session| session.set_text(id, &text))
}

#[tauri::command(async)]
fn undo(desk: Managed) -> Reported<()> {
    edit(&desk, Session::undo)
}

#[tauri::command(async)]
fn redo(desk: Managed) -> Reported<()> {
    edit(&desk, Session::redo)
}

#[tauri::command(async)]
fn flush(desk: Managed) -> Reported<()> {
    edit(&desk, Session::flush)
}

#[tauri::command(async)]
fn panel(desk: Managed, row: RowId) -> Reported<Option<Panel>> {
    desk.panel(row)
}

#[tauri::command(async)]
fn plugin_action(desk: Managed, plugin: PluginId, row: RowId, action: String) -> Reported<()> {
    desk.send(&plugin, row, Event::Action { row, action })
}

#[tauri::command(async)]
fn plugin_slot(
    desk: Managed,
    plugin: PluginId,
    row: RowId,
    slot: String,
    value: SlotValue,
) -> Reported<()> {
    desk.send(&plugin, row, Event::SlotChanged { row, slot, value })
}

#[tauri::command(async)]
fn artifact(desk: Managed, plugin: PluginId, path: String) -> Reported<Response> {
    desk.artifact(&plugin, &path).map(Response::new)
}

#[tauri::command(async)]
fn plugins(desk: Managed) -> Reported<Vec<PluginView>> {
    desk.plugins()
}

#[tauri::command(async)]
fn enable_plugin(desk: Managed, plugin: PluginId, is_enabled: bool) -> Reported<()> {
    desk.decide(&plugin, |settings, manifest| {
        if is_enabled {
            settings.enable(manifest)
        } else {
            settings.disable(manifest)
        }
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
fn reload_plugin(desk: Managed, plugin: PluginId) -> Reported<()> {
    desk.decide(&plugin, |_, _| Ok(()))
}

#[tauri::command(async)]
fn watch(desk: Managed, changed: Channel<()>) {
    desk.watch(move || {
        // Fails only while the window closes.
        let _ = changed.send(());
    });
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            app.manage(Arc::new(Desk::new(dir)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_script,
            window,
            search,
            insert_row,
            delete_row,
            set_text,
            undo,
            redo,
            flush,
            panel,
            plugin_action,
            plugin_slot,
            artifact,
            plugins,
            enable_plugin,
            approve_plugin,
            revoke_plugin,
            set_origin,
            reload_plugin,
            watch
        ])
        .run(tauri::generate_context!())
}
