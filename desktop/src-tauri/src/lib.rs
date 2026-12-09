//! PhonePigeon for Windows and Linux. The Rust side owns every secret and socket; the web UI only ever
//! sees decrypted protocol bodies. Wire-compatible with the Mac and Android apps (see `crypto.rs`).

mod clipboard;
mod core;
mod crypto;
mod media;
mod store;
mod wire;

use crate::core::{Core, NearbyPhone, NearbyState, PhoneInfo};
use std::sync::{Arc, Mutex};
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Manager, State};

struct App {
    core: Arc<Core>,
    /// What the floating call window shows (JSON from the main window), kept here because that window loads after it is asked for.
    call_panel: Mutex<Option<serde_json::Value>>,
    screen: Mutex<std::collections::HashMap<String, tauri::async_runtime::JoinHandle<()>>>,
}

#[tauri::command]
fn phones(app: State<'_, App>) -> Vec<PhoneInfo> {
    app.core.phones()
}

#[tauri::command]
fn device_info(app: State<'_, App>) -> serde_json::Value {
    serde_json::json!({ "name": core::device_name(), "fingerprint": app.core.own_fingerprint(), "lan_port": app.core.lan_port() })
}

#[tauri::command(async)] // encryption and disk work: not on the window's thread
fn send(app: State<'_, App>, phone_id: String, body: serde_json::Value) -> bool {
    app.core.transmit(&phone_id, body)
}

#[tauri::command]
fn nearby_phones(app: State<'_, App>) -> Vec<NearbyPhone> {
    app.core.nearby_phones()
}

#[tauri::command]
fn nearby_state(app: State<'_, App>) -> NearbyState {
    app.core.nearby_state()
}

#[tauri::command]
fn nearby_begin(app: State<'_, App>, id: String) {
    app.core.nearby_begin(id)
}

#[tauri::command]
fn nearby_confirm(app: State<'_, App>) {
    app.core.nearby_confirm()
}

#[tauri::command]
fn nearby_cancel(app: State<'_, App>) {
    app.core.nearby_cancel()
}

#[tauri::command]
fn nearby_dismiss(app: State<'_, App>) {
    app.core.nearby_dismiss()
}

#[tauri::command(async)] // encryption and disk work: not on the window's thread
fn remove_phone(app: State<'_, App>, phone_id: String) {
    app.core.remove_phone(&phone_id)
}

#[tauri::command(async)] // encryption and disk work: not on the window's thread
fn snapshot_load(app: State<'_, App>, phone_id: String) -> Option<String> {
    app.core.snapshot_load(&phone_id)
}

#[tauri::command(async)] // encryption and disk work: not on the window's thread
fn snapshot_save(app: State<'_, App>, phone_id: String, json: String) {
    app.core.snapshot_save(&phone_id, json)
}

#[tauri::command]
fn settings_load(app: State<'_, App>) -> String {
    app.core.settings_load()
}

#[tauri::command]
fn clipboard_enable(app: State<'_, App>, on: bool) {
    app.core.clip.set_enabled(on)
}

#[tauri::command(async)] // encryption and disk work: not on the window's thread
fn settings_save(app: State<'_, App>, json: String) {
    app.core.settings_save(json)
}

fn downloads_dir() -> std::path::PathBuf {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// In the user's own cache folder: a fixed name in the shared temp folder could be prepared by another user. Emptied at start.
fn preview_dir() -> std::path::PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("PhonePigeon").join("preview")
}

/// `<video>` asks for "everything from N on", and the whole answer is held in memory: hand it out in pieces instead.
fn clamp_range(range: &str) -> String {
    const PIECE: u64 = 4 << 20;
    let Some((start, end)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else { return range.to_string() };
    let Ok(start) = start.trim().parse::<u64>() else { return range.to_string() };
    let last = start.saturating_add(PIECE - 1);
    let end = end.trim().parse::<u64>().map(|e| e.min(last)).unwrap_or(last);
    format!("bytes={start}-{end}")
}

#[cfg(test)]
mod tests {
    use super::clamp_range;

    #[test]
    fn open_ended_ranges_are_cut_into_pieces() {
        assert_eq!(clamp_range("bytes=0-"), "bytes=0-4194303");
        assert_eq!(clamp_range("bytes=100-199"), "bytes=100-199");
        assert_eq!(clamp_range("bytes=0-99999999"), "bytes=0-4194303");
        assert_eq!(clamp_range("bytes=-500"), "bytes=-500");
        assert_eq!(clamp_range("bytes=0-1,5-9"), "bytes=0-4194303");
    }
}

/// The largest file shown in one piece (photos); anything bigger has to be asked for in ranges.
const MAX_WHOLE: u64 = 256 << 20;

#[tauri::command]
async fn media_download(
    app: AppHandle, state: State<'_, App>, phone_id: String, id: String, path: String, media_id: Option<i64>, name: String, size: u64,
    to_temp: Option<bool>, into: Option<String>,
) -> Result<String, String> {
    let ep = state.core.media_endpoint(&phone_id).ok_or("The phone's media server isn't reachable. Both devices need to be on the same Wi-Fi.")?;
    let dir = if to_temp.unwrap_or(false) {
        let d = preview_dir();
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        d
    } else if let Some(dir) = into.map(std::path::PathBuf::from) {
        if !dir.starts_with(downloads_dir()) || dir.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("Refused a folder outside Downloads.".into());
        }
        dir
    } else {
        downloads_dir()
    };
    media::download(app, ep, id, path, media_id, name, size, dir).await.map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
async fn media_upload(app: AppHandle, state: State<'_, App>, phone_id: String, id: String, local: String, folder: String) -> Result<(), String> {
    let ep = state.core.media_endpoint(&phone_id).ok_or("The phone's media server isn't reachable.")?;
    media::upload(app, ep, id, std::path::PathBuf::from(local), folder).await
}

#[tauri::command]
fn screen_start(app: AppHandle, state: State<'_, App>, phone_id: String) -> Result<(), String> {
    let ep = state.core.media_endpoint(&phone_id).ok_or("The phone's media server isn't reachable.")?;
    let pid = phone_id.clone();
    let handle = tauri::async_runtime::spawn(async move {
        use tauri::Emitter;
        let r = media::screen_stream(app.clone(), ep, pid.clone()).await;
        let _ = app.emit("screen_end", serde_json::json!({ "phone_id": pid, "error": r.err() }));
    });
    if let Some(old) = state.screen.lock().unwrap().insert(phone_id, handle) {
        old.abort();
    }
    Ok(())
}

#[tauri::command]
fn screen_stop(state: State<'_, App>, phone_id: String) {
    if let Some(h) = state.screen.lock().unwrap().remove(&phone_id) {
        h.abort();
    }
}

#[tauri::command]
fn reveal_in_folder(path: String) {
    let p = std::path::PathBuf::from(&path);
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or(p);
    let _ = open_path(&dir);
}

fn open_path(p: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut c = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(p).spawn().map(|_| ())
}

// ---------------------------------------------------------------- floating call window, tray

/// Whether there is a tray icon to bring a closed window back.
struct HasTray(bool);

fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[tauri::command(async)]
fn show_main(app: AppHandle) {
    show_main_window(&app);
}

const PANEL: (f64, f64) = (370.0, 104.0);

/// Shows the small always-on-top call window with `call`, or hides it (`null`). It is shown over every workspace and never
/// takes the keyboard from what the user is doing. (async: creating a window from a sync command can deadlock on Windows.)
#[tauri::command(async)]
fn call_panel(app: AppHandle, state: State<'_, App>, call: Option<serde_json::Value>) {
    use tauri::Emitter;
    let shown = call.is_some();
    *state.call_panel.lock().unwrap() = call.clone();
    let _ = app.emit("call_panel", &call);
    let existing = app.get_webview_window("call");
    if !shown {
        if let Some(w) = existing {
            let _ = w.hide();
        }
        return;
    }
    let w = match existing {
        Some(w) => w,
        None => {
            let built = tauri::WebviewWindowBuilder::new(&app, "call", tauri::WebviewUrl::App("index.html#callpanel".into()))
                .title("PhonePigeon call")
                .inner_size(PANEL.0, PANEL.1)
                .resizable(false)
                .decorations(false)
                .always_on_top(true)
                .visible_on_all_workspaces(true)
                .skip_taskbar(true)
                .focused(false)
                .visible(false)
                .build();
            match built {
                Ok(w) => w,
                Err(e) => {
                    log::warn!("could not open the call window: {e}");
                    return;
                }
            }
        }
    };
    // Top right of the screen, where notifications appear too.
    if let Ok(Some(m)) = w.primary_monitor() {
        let scale = m.scale_factor();
        let (x, y) = (m.position().x as f64 / scale, m.position().y as f64 / scale);
        let width = m.size().width as f64 / scale;
        let _ = w.set_position(tauri::LogicalPosition::new(x + width - PANEL.0 - 16.0, y + 40.0));
    }
    let _ = w.show();
    let _ = w.set_always_on_top(true);
}

#[tauri::command]
fn call_panel_state(state: State<'_, App>) -> Option<serde_json::Value> {
    state.call_panel.lock().unwrap().clone()
}

/// A button in the floating window: the main window owns the call, so it carries it out.
#[tauri::command]
fn call_panel_action(app: AppHandle, action: String) {
    use tauri::Emitter;
    let _ = app.emit_to("main", "call_panel_action", action);
}

/// The tray library is loaded at run time on Linux and aborts the app when it is missing: look before using it.
fn tray_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        return [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"]
            .iter()
            .any(|name| unsafe { !libc::dlopen(name.as_ptr(), libc::RTLD_LAZY).is_null() });
    }
    #[cfg(not(target_os = "linux"))]
    true
}

fn make_tray(app: &AppHandle) -> bool {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    if !tray_available() {
        return false;
    }
    let build = || -> tauri::Result<()> {
        let open = MenuItem::with_id(app, "open", "Open PhonePigeon", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
        let mut tray = TrayIconBuilder::with_id("pigeon")
            .tooltip("PhonePigeon")
            .menu(&Menu::with_items(app, &[&open, &quit])?)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id.as_ref() {
                "open" => show_main_window(app),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_main_window(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app).map(|_| ())
    };
    build().map_err(|e| log::warn!("no tray icon: {e}")).is_ok()
}

// ---------------------------------------------------------------- folders

/// Makes a new folder for a phone folder that is being downloaded: in Downloads, or inside `parent` (a folder made by this command).
#[tauri::command(async)]
fn media_download_folder_dir(name: String, parent: Option<String>) -> Result<String, String> {
    let base = downloads_dir();
    let dir = match parent {
        Some(p) => {
            let p = std::path::PathBuf::from(p);
            if !p.starts_with(&base) || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
                return Err("Refused a folder outside Downloads.".into());
            }
            p
        }
        None => base,
    };
    let target = media::unique_path(&dir, &media::safe_file_name(&name));
    std::fs::create_dir(&target).map_err(|e| e.to_string())?;
    Ok(target.to_string_lossy().to_string())
}

#[derive(serde::Serialize)]
struct LocalFile {
    local: String,
    /// Folder on the phone, relative to where the drop went ("" or "Trip/Day 1").
    folder: String,
}

/// The files behind dropped paths, folders included (hidden files and links are left out).
#[tauri::command(async)]
fn expand_paths(paths: Vec<String>) -> Vec<LocalFile> {
    fn walk(p: &std::path::Path, folder: &str, out: &mut Vec<LocalFile>, depth: usize) {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { return };
        let Ok(meta) = std::fs::symlink_metadata(p) else { return };
        if meta.is_file() {
            out.push(LocalFile { local: p.to_string_lossy().to_string(), folder: folder.to_string() });
        } else if meta.is_dir() && depth < 24 {
            let inner = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
            for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                if !e.file_name().to_string_lossy().starts_with('.') && out.len() < 5000 {
                    walk(&e.path(), &inner, out, depth + 1);
                }
            }
        }
    }
    let mut out = Vec::new();
    for p in &paths {
        walk(std::path::Path::new(p), "", &mut out, 0);
    }
    out
}

/// A new identity key: every phone has to be paired again. The app restarts with it.
#[tauri::command(async)]
fn rotate_identity(app: AppHandle, state: State<'_, App>) {
    state.core.forget_everything();
    store::rotate_identity();
    app.restart();
}

/// `pigeon://localhost/<phone id>/media/...`: forwards GET requests (with Range) to the phone's pinned-TLS server so
/// `<img>` and `<video>` can use phone files directly without the bytes ever leaving the app.
fn media_protocol(app: &AppHandle, request: tauri::http::Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    let state = app.state::<App>();
    let core = state.core.clone();
    tauri::async_runtime::spawn(async move {
        let fail = |code: StatusCode| Response::builder().status(code).header("Access-Control-Allow-Origin", "*").body(Vec::new()).unwrap();
        let uri = request.uri();
        log::debug!("media request {}", uri.path());
        let mut segs = uri.path().trim_start_matches('/').splitn(2, '/');
        let phone_id = segs.next().unwrap_or("").to_string();
        let rest = format!("/{}", segs.next().unwrap_or(""));
        if !rest.starts_with("/media/") || rest.contains("..") {
            return responder.respond(fail(StatusCode::BAD_REQUEST));
        }
        let Some(ep) = core.media_endpoint(&phone_id) else {
            log::warn!("media request but no endpoint for phone {phone_id}");
            return responder.respond(fail(StatusCode::SERVICE_UNAVAILABLE));
        };
        let Some(client) = ep.client() else { return responder.respond(fail(StatusCode::INTERNAL_SERVER_ERROR)) };
        let mut req = ep.authorized(&client, &ep.url(&rest, uri.query().unwrap_or("")));
        if let Some(r) = request.headers().get("range").and_then(|v| v.to_str().ok()) {
            req = req.header("Range", clamp_range(r));
        }
        match req.send().await {
            Ok(r) if r.content_length().unwrap_or(0) > MAX_WHOLE => responder.respond(fail(StatusCode::PAYLOAD_TOO_LARGE)),
            Ok(r) => {
                let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut b = Response::builder().status(status).header("Access-Control-Allow-Origin", "*");
                for h in ["content-type", "content-range", "accept-ranges", "content-length"] {
                    if let Some(v) = r.headers().get(h) {
                        b = b.header(h, v.as_bytes());
                    }
                }
                match r.bytes().await {
                    Ok(bytes) => responder.respond(b.body(bytes.to_vec()).unwrap()),
                    Err(_) => responder.respond(fail(StatusCode::BAD_GATEWAY)),
                }
            }
            Err(e) => {
                log::warn!("media request to the phone failed: {e}");
                responder.respond(fail(StatusCode::BAD_GATEWAY))
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = env_logger::try_init();
    let _ = rustls::crypto::ring::default_provider().install_default();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("pigeon", |ctx, req, responder| media_protocol(ctx.app_handle(), req, responder))
        .setup(|app| {
            let _ = std::fs::remove_dir_all(preview_dir());
            let core = Core::new(app.handle().clone());
            core.start();
            app.manage(App { core, call_panel: Mutex::new(None), screen: Mutex::new(Default::default()) });
            let tray = make_tray(app.handle());
            app.manage(HasTray(tray));
            // Testing only: shows the floating call window with a made-up call.
            if std::env::var("PHONEPIGEON_DEMO_CALL").as_deref() == Ok("1") {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    let call = serde_json::json!({ "id": "demo", "name": "Sara Thomas", "number": "+91 95678 89900", "sim": "SIM 2 · Airtel",
                        "state": "RINGING_INCOMING", "startedAt": 0, "muted": false, "theme": "system" });
                    call_panel(handle.clone(), handle.state::<App>(), Some(call));
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // Like the Mac app: closing the window keeps PhonePigeon running, so calls, texts and scheduled items still work.
                tauri::WindowEvent::CloseRequested { api, .. } if window.state::<HasTray>().0 => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                tauri::WindowEvent::Destroyed => {
                    window.state::<App>().core.shutdown();
                    window.app_handle().exit(0); // a floating call window must not keep the app alive
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            phones, device_info, send, nearby_phones, nearby_state, nearby_begin, nearby_confirm, nearby_cancel, nearby_dismiss,
            remove_phone, snapshot_load, snapshot_save, settings_load, settings_save, media_download, media_upload, screen_start,
            screen_stop, reveal_in_folder, call_panel, call_panel_state, call_panel_action, show_main, media_download_folder_dir, expand_paths, rotate_identity, clipboard_enable,
        ])
        .build(tauri::generate_context!())
        .expect("error while running PhonePigeon")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<App>().core.shutdown();
            }
        });
}
