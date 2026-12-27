use crate::models::FrpPanelSettings;
use rusqlite::{params, Connection, OptionalExtension, Result};

pub struct FrpPanelRepository;

impl FrpPanelRepository {
    /// Reads the frp-panel client settings of a tunnel; `None` if the tunnel
    /// has no frp-panel row (e.g. it is an frpc or cloudflared tunnel).
    pub fn get(conn: &Connection, tunnel_id: &str) -> Result<Option<FrpPanelSettings>> {
        conn.query_row(
            "SELECT id, frpp_version, custom_frpp_path, client_id, client_secret, rpc_url, api_url
             FROM t_frpcd_frpp_tunnels WHERE id = ?1",
            params![tunnel_id],
            |row| {
                Ok(FrpPanelSettings {
                    tunnel_id: row.get(0)?,
                    frpp_version: row.get(1)?,
                    custom_frpp_path: row.get(2)?,
                    client_id: row.get(3)?,
                    client_secret: row.get(4)?,
                    rpc_url: row.get(5)?,
                    api_url: row.get(6)?,
                })
            },
        )
        .optional()
    }

    /// Inserts or updates the row; the tunnel row must exist.
    pub fn save(conn: &Connection, settings: &FrpPanelSettings) -> Result<()> {
        conn.execute(
            "INSERT INTO t_frpcd_frpp_tunnels (
                id, frpp_version, custom_frpp_path, client_id, client_secret, rpc_url, api_url
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                frpp_version = excluded.frpp_version,
                custom_frpp_path = excluded.custom_frpp_path,
                client_id = excluded.client_id,
                client_secret = excluded.client_secret,
                rpc_url = excluded.rpc_url,
                api_url = excluded.api_url",
            params![
                settings.tunnel_id,
                settings.frpp_version,
                settings.custom_frpp_path,
                settings.client_id,
                settings.client_secret,
                settings.rpc_url,
                settings.api_url,
            ],
        )?;
        Ok(())
    }

    /// Checks the required fields; returns the invalid field name.
    pub fn validate(settings: &FrpPanelSettings) -> std::result::Result<(), &'static str> {
        if settings.client_id.trim().is_empty() {
            return Err("clientId");
        }
        if settings.client_secret.trim().is_empty() {
            return Err("clientSecret");
        }
        if settings.rpc_url.trim().is_empty() {
            return Err("rpcUrl");
        }
        if settings.api_url.trim().is_empty() {
            return Err("apiUrl");
        }
        Ok(())
    }
}
