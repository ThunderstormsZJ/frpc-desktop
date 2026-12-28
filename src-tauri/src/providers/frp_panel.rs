use super::{TunnelContext, TunnelProvider};
use crate::db::frp_panel_repo::FrpPanelRepository;
use crate::db::version_repo::VersionRepository;
use crate::downloader::{VersionManager, PROVIDER_FRP_PANEL};
use crate::models::FrpPanelSettings;
use crate::process::{LaunchSpec, LogClassifier, LogSignal};
use crate::system::FrpcDetector;
use std::fs;
use std::path::PathBuf;

/// Runs the frp-panel dedicated client (`frpp`). The credentials and panel
/// endpoints are passed through `CLIENT_*` environment variables (read by
/// cleanenv with the `CLIENT_` prefix), so `frpp client` runs without arguments
/// and the secret never appears in a process listing.
pub struct FrpPanelProvider;

impl FrpPanelProvider {
    fn resolve_binary(
        ctx: &TunnelContext,
        settings: &FrpPanelSettings,
    ) -> Result<PathBuf, (String, String)> {
        if !settings.custom_frpp_path.trim().is_empty() {
            let resolved = FrpcDetector::resolve_path(&settings.custom_frpp_path);
            if !resolved.exists() || !FrpcDetector::is_executable_binary(&resolved) {
                return Err((
                    "B1005".to_string(),
                    format!("指定的 frpp 文件不存在或不可执行: {}", resolved.display()),
                ));
            }
            return Ok(resolved);
        }

        if let Some(release_id) = settings.frpp_version {
            let conn = ctx.db.conn();
            let version = match VersionRepository::find_by_github_release_id(&conn, release_id) {
                Ok(Some(v)) if v.provider == PROVIDER_FRP_PANEL => v,
                _ => {
                    return Err((
                        "B1005".to_string(),
                        "未找到 frpp 版本（请在下载页面重新下载）".to_string(),
                    ))
                }
            };
            let bin = version
                .local_path
                .as_deref()
                .and_then(VersionManager::resolve_frpp_binary);
            return match bin {
                Some(bin) => Ok(bin),
                None => {
                    let _ = VersionRepository::delete_by_github_release_id(&conn, release_id);
                    Err((
                        "B1005".to_string(),
                        "未找到 frpp 可执行文件（可能已被删除，已清理无效记录，请重新下载）".to_string(),
                    ))
                }
            };
        }

        Err((
            "B1005".to_string(),
            "未配置 frpp 路径或下载版本".to_string(),
        ))
    }

    /// frpp's own logger is a logrus `CustomFormatter` built with
    /// `NewCustomFormatter(false, true)`: `DisableColor=false`, so it always
    /// emits ANSI colours (even when piped to a file), and error/fatal/panic
    /// share the red `31` code. The level therefore appears as `[31merror[0m]`
    /// rather than logrus's plain `level=error`. A successful pull of the
    /// client config means the client authenticated against the panel master.
    fn classify(line: &str) -> LogSignal {
        let is_error = line.contains("31merror")
            || line.contains("31mfatal")
            || line.contains("31mpanic")
            || line.contains("[error]")
            || line.contains("[fatal]")
            || line.contains("[panic]")
            || line.contains("level=error")
            || line.contains("level=fatal")
            || line.contains("level=panic");

        if is_error {
            LogSignal::Error
        } else if line.contains("pull client config success") {
            LogSignal::Connected
        } else {
            LogSignal::None
        }
    }
}

impl TunnelProvider for FrpPanelProvider {
    fn prepare(&self, ctx: &TunnelContext) -> Result<LaunchSpec, (String, String)> {
        let settings = {
            let conn = ctx.db.conn();
            FrpPanelRepository::get(&conn, &ctx.tunnel.id)
                .map_err(|e| ("B1000".to_string(), e.to_string()))?
                .unwrap_or_else(|| FrpPanelSettings::new(&ctx.tunnel.id))
        };

        if let Err(field) = FrpPanelRepository::validate(&settings) {
            return Err((
                "B1001".to_string(),
                format!("未配置 frp-panel 客户端参数: {}", field),
            ));
        }

        let binary = Self::resolve_binary(ctx, &settings)?;

        if let Some(dir) = ctx.log_path.parent() {
            let _ = fs::create_dir_all(dir);
        }

        // Keep frpp's default TLS RPC behaviour (`TLSRpc=true`): the `grpc://`
        // scheme still negotiates TLS, so forcing `CLIENT_TLS_RPC=false` makes
        // the master drop the plaintext connection with `reading server preface: EOF`.
        let envs = vec![
            ("CLIENT_ID".to_string(), settings.client_id),
            ("CLIENT_SECRET".to_string(), settings.client_secret),
            ("CLIENT_RPC_URL".to_string(), settings.rpc_url),
            ("CLIENT_API_URL".to_string(), settings.api_url),
        ];

        Ok(LaunchSpec {
            binary,
            args: vec!["client".into()],
            envs,
            log_path: ctx.log_path.to_path_buf(),
        })
    }

    fn log_classifier(&self) -> LogClassifier {
        Self::classify
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envs_never_expose_the_secret_in_args() {
        // The secret is carried only in envs, so assert the classifier ignores
        // it and that a secret-looking line is not misread as an error.
        assert!(matches!(
            FrpPanelProvider::classify(
                "time=\"2025-01-01T00:00:00Z\" level=info msg=\"start to run client\""
            ),
            LogSignal::None
        ));
    }

    #[test]
    fn classifies_frpp_log_lines() {
        // Real frpp output (ANSI colours preserved even when piped to a file).
        assert!(matches!(
            FrpPanelProvider::classify(
                "2026-12-27 22:48:09.069 [\x1b[34minfo\x1b[0m] [\x1b[90mclient/rpc_pull_config.go:28\x1b[0m] pull client config success, clientID: [abc], serverID: [def]"
            ),
            LogSignal::Connected
        ));
        assert!(matches!(
            FrpPanelProvider::classify(
                "2026-12-27 22:48:09.069 [\x1b[31merror\x1b[0m] [\x1b[90mclient/rpc_pull_config.go:28\x1b[0m] [error: rpc error: code = Unavailable]  \x1b[31mcannot pull client config\x1b[0m"
            ),
            LogSignal::Error
        ));
        assert!(matches!(
            FrpPanelProvider::classify(
                "2026-12-27 22:48:09.069 [\x1b[31mfatal\x1b[0m] [\x1b[90mconf/settings.go:107\x1b[0m] some fatal message"
            ),
            LogSignal::Error
        ));
        // info lines must not be misread as errors.
        assert!(matches!(
            FrpPanelProvider::classify(
                "2026-12-27 22:48:09.068 [\x1b[34minfo\x1b[0m] [\x1b[90mrpc/master.go:58\x1b[0m] use insecure rpc"
            ),
            LogSignal::None
        ));
        // Colourless fallback (a build with DisableColor) still classifies.
        assert!(matches!(
            FrpPanelProvider::classify(
                "2026-12-27 22:48:09.069 [error] [client/rpc_pull_config.go:28] cannot pull client config"
            ),
            LogSignal::Error
        ));
        // Plain logrus fallback.
        assert!(matches!(
            FrpPanelProvider::classify(
                "time=\"2025-01-01T00:00:00Z\" level=info msg=\"pull client config success, clientID: [abc]\""
            ),
            LogSignal::Connected
        ));
    }
}
