use crate::{
    autostart, firewall,
    host::{self, HostHandle},
    watched::Watched,
};
use agentsdash::app::{Paths, dispatch_with_input, usage};
use serde_json::{Value, json};
use std::{
    io::{self, BufWriter, Cursor, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Emitter, State};

const CANCELLED: &str = "Export cancelled";

pub struct AppContext {
    pub host: HostHandle,
    export: ExportSlot,
    watched: Mutex<Watched>,
}

impl AppContext {
    pub fn new(host: HostHandle) -> Self {
        Self {
            host,
            export: ExportSlot::default(),
            watched: Mutex::default(),
        }
    }

    /// Tells the host what the user can see now. The lock keeps the messages in the order of the changes.
    pub fn watch(&self, change: impl FnOnce(&mut Watched) -> Option<Value>) {
        let mut seen = self.watched.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(message) = change(&mut seen) {
            self.host.fire("watched", message);
        }
    }

    pub fn is_exporting(&self) -> bool {
        self.export
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
}

/// Returns raw JSON text so JavaScript can parse lossless 64-bit event IDs before JSON.parse.
#[tauri::command]
pub async fn dispatch_query(args: Vec<String>, stdin: Option<String>) -> Result<String, String> {
    if args.first().is_some_and(|cmd| cmd == "optimize") {
        return Err("Use the dedicated resource request.".into());
    }
    run_query(args, stdin).await
}

async fn run_query(args: Vec<String>, stdin: Option<String>) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let mut argv = Vec::with_capacity(args.len() + 1);
        argv.push("agentsdash".to_owned());
        argv.extend(args);
        let input = Cursor::new(stdin.unwrap_or_default().into_bytes());
        let mut out = Vec::new();
        match dispatch_with_input(&argv, input, &mut out) {
            Ok(Some(value)) => serde_json::to_string(&value).map_err(|e| e.to_string()),
            Ok(None) => Ok("null".to_owned()),
            Err(err) => Err(err.to_string()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn check_resource_action(label: &str, request: &Value) -> Result<(), String> {
    if label != "main" {
        return Err("Only the main window can manage resources.".into());
    }
    match request.get("action").and_then(Value::as_str) {
        Some(
            "scan" | "storage" | "status" | "clean" | "stop" | "cleanStorage" | "protect"
            | "configure",
        ) => Ok(()),
        _ => Err("Unrecognized resource action.".into()),
    }
}

#[tauri::command]
pub async fn resource_request(
    window: tauri::WebviewWindow,
    request: Value,
) -> Result<String, String> {
    check_resource_action(window.label(), &request)?;
    run_query(vec!["optimize".into(), request.to_string()], None).await
}

#[tauri::command]
pub fn startup_settings(window: tauri::WebviewWindow) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if window.label() != "main" {
        return Err("Open startup settings from the main window.".into());
    }
    window
        .opener()
        .open_url("ms-settings:startupapps", None::<&str>)
        .map_err(|e| e.to_string())
}

/// Returns false when the user declines the request of Windows.
#[tauri::command]
pub async fn allow_connections(window: tauri::WebviewWindow) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("Change the firewall from the main window.".into());
    }
    // Windows shows its request in front of this window.
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    #[cfg(not(windows))]
    let owner = 0;
    tokio::task::spawn_blocking(move || firewall::allow(owner))
        .await
        .map_err(|e| e.to_string())?
}

/// The session that the Sessions page shows, or none once the page closes.
#[tauri::command]
pub fn watch_session(ctx: State<'_, AppContext>, session: Option<String>) {
    ctx.watch(|seen| seen.open(session));
}

#[tauri::command]
pub fn host_state(ctx: State<'_, AppContext>) -> Value {
    ctx.host.current_state()
}

#[tauri::command]
pub async fn host_send(
    ctx: State<'_, AppContext>,
    op: String,
    data: Option<Value>,
) -> Result<Value, String> {
    ctx.host.send(&op, data.unwrap_or_else(|| json!({}))).await
}

#[tauri::command]
pub async fn host_readings(ctx: State<'_, AppContext>, after: i64) -> Result<Value, String> {
    ctx.host.send("mac", json!({ "after": after })).await
}

#[tauri::command]
pub async fn usage_read() -> Result<Value, String> {
    tokio::task::spawn_blocking(|| {
        let paths = Paths::from_env().map_err(|e| e.to_string())?;
        usage(&paths).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

type ExportSlot = Arc<Mutex<Option<Arc<AtomicBool>>>>;

struct ExportRun {
    slot: ExportSlot,
    cancelled: Arc<AtomicBool>,
}

impl ExportRun {
    fn begin(slot: &ExportSlot) -> Result<Self, String> {
        let mut active = slot.lock().unwrap_or_else(|e| e.into_inner());
        if active.is_some() {
            return Err("An export is already in progress.".into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        *active = Some(cancelled.clone());
        Ok(Self {
            slot: slot.clone(),
            cancelled,
        })
    }
}

impl Drop for ExportRun {
    fn drop(&mut self) {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

struct CancellableWriter<W: Write, F: FnMut(u64)> {
    inner: W,
    cancel: Arc<AtomicBool>,
    written: u64,
    last_emit: u64,
    on_progress: F,
}

impl<W: Write, F: FnMut(u64)> Write for CancellableWriter<W, F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            // Never return ErrorKind::Interrupted because Write::write_all retries Interrupted forever.
            return Err(io::Error::other(CANCELLED));
        }
        let n = self.inner.write(buf)?;
        self.written += n as u64;
        if self.written - self.last_emit >= 1024 * 1024 {
            self.last_emit = self.written;
            (self.on_progress)(self.written);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other(CANCELLED));
        }
        self.inner.flush()
    }
}

fn write_export_safely(
    dest: &Path,
    run: ExportRun,
    write_payload: impl FnOnce(&mut dyn Write) -> Result<(), String>,
    mut on_progress: impl FnMut(u64),
) -> Result<u64, String> {
    let dir = dest
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let bytes = {
        let mut writer = CancellableWriter {
            inner: BufWriter::with_capacity(64 * 1024, temp.as_file_mut()),
            cancel: run.cancelled.clone(),
            written: 0,
            last_emit: 0,
            on_progress: &mut on_progress,
        };
        write_payload(&mut writer).map_err(|error| {
            if run.cancelled.load(Ordering::Acquire) {
                CANCELLED.into()
            } else {
                error
            }
        })?;
        writer.flush().map_err(|e| e.to_string())?;
        writer.written
    };
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    if run.cancelled.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    // The temporary file and the destination live on the same volume. No unlink on failure.
    temp.persist(dest).map_err(|e| e.error.to_string())?;
    on_progress(bytes);
    Ok(bytes)
}

fn annual_png(name: &str, png: &[u8]) -> bool {
    name.starts_with("agentsDash-")
        && name.ends_with(".png")
        && name[..name.len() - 4]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && png.len() <= 32 * 1024 * 1024
        && png.starts_with(b"\x89PNG\r\n\x1a\n")
}

#[tauri::command]
pub async fn save_annual(
    window: tauri::WebviewWindow,
    ctx: State<'_, AppContext>,
    request: tauri::ipc::Request<'_>,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Err("Expected PNG data.".into());
    };
    let name = request
        .headers()
        .get("x-annual-name")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if window.label() != "main" || !annual_png(name, png) {
        return Err("Invalid annual report.".into());
    }
    let name = name.to_owned();
    let bytes = png.clone();
    let slot = ctx.export.clone();
    tokio::task::spawn_blocking(move || {
        let Some(file) = window
            .dialog()
            .file()
            .add_filter("PNG", &["png"])
            .set_file_name(name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let dest = file.into_path().map_err(|e| e.to_string())?;
        if !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            return Err("Choose a PNG file.".into());
        }
        write_export_safely(
            &dest,
            ExportRun::begin(&slot)?,
            |writer| writer.write_all(&bytes).map_err(|e| e.to_string()),
            |_| {},
        )?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn export_requests(
    app: AppHandle,
    ctx: State<'_, AppContext>,
    scope: String,
    destination: String,
) -> Result<u64, String> {
    let run = ExportRun::begin(&ctx.export)?;
    tokio::task::spawn_blocking(move || {
        let dest = PathBuf::from(&destination);
        write_export_safely(
            &dest,
            run,
            |writer| {
                let argv = vec!["agentsdash".to_owned(), "export".to_owned(), scope];
                dispatch_with_input(&argv, io::empty(), writer)
                    .map(|_| ())
                    .map_err(|_| {
                        "Request export did not finish. Check free space and source access.".into()
                    })
            },
            |bytes| {
                let _ = app.emit("export-progress", bytes);
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn cancel_export(ctx: State<'_, AppContext>) {
    if let Some(cancelled) = ctx
        .export
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        cancelled.store(true, Ordering::Release);
    }
}

#[tauri::command]
pub fn autostart_get() -> Result<bool, String> {
    autostart::is_enabled()
}

#[tauri::command]
pub fn autostart_set(enabled: bool) -> Result<(), String> {
    autostart::set_enabled(enabled)
}

#[tauri::command]
pub fn quit_app(ctx: State<'_, AppContext>, now: bool) {
    ctx.host.fire("quit", json!({ "now": now }));
}

#[tauri::command]
pub fn show_window(app: AppHandle) {
    crate::show_main_window(&app);
}

/// For the commands that start an agent through the gateway.
#[tauri::command]
pub fn cli_path() -> Option<PathBuf> {
    host::cli_path()
}
