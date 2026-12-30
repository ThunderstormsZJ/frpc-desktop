//! Platform abstraction shared by the Tauri desktop app and the fnOS web
//! server. Core modules (process supervision, log streaming, discovery,
//! diagnostics, IPC dispatch) talk to this type instead of `tauri::AppHandle`,
//! so the fnOS server can reuse them without a desktop/webview runtime.

use crate::models::ApiResponse;
#[cfg(feature = "desktop")]
use crate::system::SystemService;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

type EventCallback = Arc<dyn Fn(&str, Value) + Send + Sync>;

#[derive(Clone)]
pub struct Host {
    emit_fn: EventCallback,
    refresh_tray_fn: Arc<dyn Fn(&str, bool, bool) + Send + Sync>,
    autostart_fn: Arc<dyn Fn(bool) + Send + Sync>,
    restart_fn: Arc<dyn Fn() + Send + Sync>,
    open_path_fn: Arc<dyn Fn(&Path) + Send + Sync>,
    open_url_fn: Arc<dyn Fn(&str) + Send + Sync>,
    native_dialogs: bool,
    #[cfg(feature = "desktop")]
    app: Option<tauri::AppHandle>,
}

impl Host {
    /// Creates a host backed by a custom event callback. Platform actions
    /// (tray, autostart, restart, opening files) are no-ops.
    pub fn with_emitter(emit: EventCallback) -> Self {
        Self {
            emit_fn: emit,
            refresh_tray_fn: Arc::new(|_, _, _| {}),
            autostart_fn: Arc::new(|_| {}),
            restart_fn: Arc::new(|| {
                log::warn!("restart requested but is not supported on this host");
            }),
            open_path_fn: Arc::new(|_| {}),
            open_url_fn: Arc::new(|_| {}),
            native_dialogs: false,
            #[cfg(feature = "desktop")]
            app: None,
        }
    }

    pub fn noop() -> Self {
        Self::with_emitter(Arc::new(|_, _| {}))
    }

    pub fn emit<T: Serialize>(&self, event: &str, payload: ApiResponse<T>) {
        let value = serde_json::to_value(payload).unwrap_or_else(|_| {
            serde_json::json!({
                "bizCode": "B1000",
                "data": null,
                "message": "Failed to serialize event payload"
            })
        });
        (self.emit_fn)(event, value);
    }

    pub fn refresh_tray(&self, language: &str, lock_enabled: bool, locked: bool) {
        (self.refresh_tray_fn)(language, lock_enabled, locked);
    }

    pub fn set_autostart(&self, enabled: bool) {
        (self.autostart_fn)(enabled);
    }

    pub fn restart(&self) {
        (self.restart_fn)();
    }

    pub fn open_path<P: AsRef<Path>>(&self, path: P) {
        (self.open_path_fn)(path.as_ref());
    }

    pub fn open_url(&self, url: &str) {
        (self.open_url_fn)(url);
    }

    pub fn supports_native_dialogs(&self) -> bool {
        self.native_dialogs
    }

    #[cfg(feature = "desktop")]
    pub fn desktop(app: tauri::AppHandle) -> Self {
        use tauri::Emitter;
        use tauri_plugin_autostart::ManagerExt;

        let emit_app = app.clone();
        let tray_app = app.clone();
        let autostart_app = app.clone();
        let restart_app = app.clone();
        let path_app = app.clone();
        let url_app = app.clone();

        Self {
            emit_fn: Arc::new(move |event, payload| {
                let _ = emit_app.emit(event, payload);
            }),
            refresh_tray_fn: Arc::new(move |language, lock_enabled, locked| {
                let _ = crate::refresh_tray_menu(&tray_app, language, lock_enabled, locked);
            }),
            autostart_fn: Arc::new(move |enabled| {
                let result = if enabled {
                    autostart_app.autolaunch().enable()
                } else {
                    autostart_app.autolaunch().disable()
                };
                if let Err(err) = result {
                    log::warn!("Failed to update autostart: {}", err);
                }
            }),
            restart_fn: Arc::new(move || restart_app.restart()),
            open_path_fn: Arc::new(move |path| {
                let _ = path_app; // keep the app handle alive for parity with the desktop runtime
                let _ = SystemService::open_path(path);
            }),
            open_url_fn: Arc::new(move |url| {
                let _ = url_app;
                let _ = SystemService::open_url(url);
            }),
            native_dialogs: true,
            app: Some(app),
        }
    }

    #[cfg(feature = "desktop")]
    pub fn desktop_app(&self) -> &tauri::AppHandle {
        self.app
            .as_ref()
            .expect("desktop_app() is only available on the desktop host")
    }
}

/// Broadcast channel backing the fnOS server's SSE event stream. Desktop
/// builds do not use it, but it is small and shared so tests can exercise the
/// same host path.
#[derive(Clone)]
pub struct EventHub {
    tx: tokio::sync::broadcast::Sender<(String, Value)>,
}

impl EventHub {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::broadcast::channel(1024);
        Self { tx }
    }

    pub fn host(&self) -> Host {
        let tx = self.tx.clone();
        Host::with_emitter(Arc::new(move |event, payload| {
            let _ = tx.send((event.to_string(), payload));
        }))
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<(String, Value)> {
        self.tx.subscribe()
    }
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}
