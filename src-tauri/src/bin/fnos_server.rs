//! fnOS Native web server entry. Reuses the same IPC dispatcher, SQLite
//! storage and tunnel runtime as the desktop app, exposing them over HTTP and
//! SSE for the fnOS unified gateway (`app.sock`) or local testing.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use frpc_desktop_lib::commands::{handle_ipc_send, AppState};
use frpc_desktop_lib::db::DbManager;
use frpc_desktop_lib::discovery::DiscoveryManager;
use frpc_desktop_lib::downloader::VersionManager;
use frpc_desktop_lib::host::{EventHub, Host};
use frpc_desktop_lib::log_stream;
use frpc_desktop_lib::models::ApiResponse;
use frpc_desktop_lib::process::RuntimeManager;
use frpc_desktop_lib::system::{self, SystemService};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct ServerCtx {
    host: Host,
    state: Arc<AppState>,
    hub: EventHub,
}

#[derive(Deserialize)]
struct IpcRequest {
    path: String,
    #[serde(default)]
    args: Option<Value>,
}

async fn ipc_send(
    State(ctx): State<ServerCtx>,
    Json(request): Json<IpcRequest>,
) -> Json<Value> {
    let response = handle_ipc_send(&ctx.host, &ctx.state, &request.path, request.args).await;
    Json(serde_json::to_value(response).unwrap_or_else(|_| {
        serde_json::to_value(ApiResponse::<Value>::internal_error(
            "Failed to serialize response",
        ))
        .unwrap_or(Value::Null)
    }))
}

async fn events(
    State(ctx): State<ServerCtx>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let receiver = ctx.hub.subscribe();
    let stream = stream::unfold(receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok((channel, payload)) => {
                    let data = json!({ "channel": channel, "payload": payload }).to_string();
                    return Some((Ok::<Event, Infallible>(Event::default().data(data)), receiver));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn health() -> StatusCode {
    StatusCode::NO_CONTENT
}

fn resolve_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FRPC_DATA_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("TRIM_PKGVAR").filter(|value| !value.is_empty()) {
        return PathBuf::from(dir).join("data");
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Frpc-Desktop")
}

fn resolve_ui_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FRPC_UI_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("ui");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    let candidate = PathBuf::from("ui");
    if candidate.is_dir() {
        return candidate;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dist-fnos")
}

fn build_router(ctx: ServerCtx, ui_dir: PathBuf) -> Router {
    let index = ui_dir.join("index.html");
    let static_service = ServeDir::new(&ui_dir).fallback(ServeFile::new(index.clone()));

    let api = Router::new()
        .route("/api/ipc", post(ipc_send))
        .route("/api/events", get(events))
        .route("/api/health", get(health))
        .route_service("/", ServeFile::new(index.clone()))
        .fallback_service(static_service)
        .with_state(ctx);

    let prefix = std::env::var("GATEWAY_PREFIX").unwrap_or_else(|_| "/app/frpc-desktop".into());
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() {
        api
    } else {
        Router::new()
            .route_service(&format!("{prefix}/"), ServeFile::new(index))
            .nest(prefix, api)
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base_dir = resolve_data_dir();
    fs::create_dir_all(&base_dir)?;
    let db_dir = base_dir.join("db");
    let config_dir = base_dir.join("config");
    let log_dir = base_dir.join("log");
    fs::create_dir_all(&config_dir)?;
    fs::create_dir_all(&log_dir)?;

    let app_log_path = log_dir.join("main.log");
    system::logger::init(&app_log_path);
    log::info!("Frpc-Desktop fnOS server v{} starting", env!("CARGO_PKG_VERSION"));

    let db = DbManager::init(&db_dir)?;
    let version_mgr = VersionManager::new(&base_dir);
    let hub = EventHub::new();
    let host = hub.host();

    let state = Arc::new(AppState {
        db,
        runtime: RuntimeManager::new(),
        discovery: Arc::new(DiscoveryManager::new()),
        version_mgr,
        app_data_dir: base_dir,
        config_dir,
        log_dir,
        app_log_path,
        locked: AtomicBool::new(false),
    });

    log_stream::attach(host.clone());
    SystemService::start_usage_poller(host.clone());

    let auto_connect = {
        let conn = state.db.conn();
        frpc_desktop_lib::db::app_config_repo::AppConfigRepository::get_system_config(&conn)
    };
    if let Ok(system_config) = &auto_connect {
        system::logger::set_level(&system_config.app_log_level);
        if system_config.auto_connect_on_startup {
            let startup_host = host.clone();
            let startup_state = state.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                for result in startup_state.launch_all(&startup_host, true).await {
                    if let Err((id, code, msg)) = result {
                        log::warn!(
                            "Auto connect tunnel {} on startup failed: [{}]: {}",
                            id,
                            code,
                            msg
                        );
                    }
                }
            });
        }
    }

    let ui_dir = resolve_ui_dir();
    let ctx = ServerCtx {
        host: host.clone(),
        state: state.clone(),
        hub,
    };
    let app = build_router(ctx, ui_dir.clone());

    let result: Result<(), Box<dyn std::error::Error>> = {
        #[cfg(unix)]
        if let Some(socket_path) =
            std::env::var_os("SOCKET_PATH").filter(|value| !value.is_empty())
        {
            let socket_path = PathBuf::from(socket_path);
            let _ = fs::remove_file(&socket_path);
            if let Some(parent) = socket_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let listener = tokio::net::UnixListener::bind(&socket_path)?;
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)
        } else {
            let addr: SocketAddr = std::env::var("FRPC_FNOS_LISTEN")
                .unwrap_or_else(|_| "127.0.0.1:9090".to_string())
                .parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            log::info!("fnOS server listening on http://{} (ui: {})", addr, ui_dir.display());
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)
        }
        #[cfg(not(unix))]
        {
            let addr: SocketAddr = std::env::var("FRPC_FNOS_LISTEN")
                .unwrap_or_else(|_| "127.0.0.1:9090".to_string())
                .parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            log::info!("fnOS server listening on http://{} (ui: {})", addr, ui_dir.display());
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)
        }
    };

    state.discovery.shutdown().await;
    if let Err(err) = state.runtime.stop_all(&host).await {
        log::warn!("Failed to stop all tunnels: {}", err);
    }
    result
}
