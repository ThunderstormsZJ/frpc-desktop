-- 007_frp_panel_tunnel.sql
-- Adds frp-panel (the frpp dedicated client) as a third tunnel provider. Must
-- run with PRAGMA foreign_keys = OFF inside a transaction because
-- t_frpcd_tunnels and t_frpcd_versions are rebuilt to widen their provider
-- CHECK constraints.

CREATE TABLE t_frpcd_tunnels_new (
  id TEXT CONSTRAINT pk_t_frpcd_tunnels PRIMARY KEY,
  name TEXT NOT NULL,
  provider TEXT NOT NULL DEFAULT 'frpc'
    CHECK (provider IN ('frpc', 'cloudflared', 'frp-panel')),
  auto_start INTEGER NOT NULL DEFAULT 0
    CHECK (auto_start IN (0, 1)),
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO t_frpcd_tunnels_new (
  id, name, provider, auto_start, sort_order, created_at, updated_at
)
SELECT id, name, provider, auto_start, sort_order, created_at, updated_at
FROM t_frpcd_tunnels;

DROP TABLE t_frpcd_tunnels;

-- t_frpcd_servers and t_frpcd_cloudflared_tunnels reference t_frpcd_tunnels by
-- name, so their foreign keys point at the rebuilt table after the rename.
ALTER TABLE t_frpcd_tunnels_new RENAME TO t_frpcd_tunnels;

CREATE INDEX IF NOT EXISTS idx_t_frpcd_tunnels_sort
  ON t_frpcd_tunnels (sort_order, created_at);

-- frp-panel client settings of a tunnel (id = t_frpcd_tunnels.id). The frpp
-- client registers with the panel master and runs frpc in-process, so only the
-- panel credentials and RPC endpoint are stored here.
CREATE TABLE IF NOT EXISTS t_frpcd_frpp_tunnels (
  id TEXT CONSTRAINT pk_t_frpcd_frpp_tunnels PRIMARY KEY,
  frpp_version INTEGER,
  custom_frpp_path TEXT NOT NULL DEFAULT '',
  client_id TEXT NOT NULL DEFAULT '',
  client_secret TEXT NOT NULL DEFAULT '',
  rpc_url TEXT NOT NULL DEFAULT '',
  api_url TEXT NOT NULL DEFAULT '',
  CONSTRAINT fk_t_frpcd_frpp_tunnels_tunnel
    FOREIGN KEY (id)
    REFERENCES t_frpcd_tunnels (id)
    ON UPDATE CASCADE
    ON DELETE CASCADE
);

-- Downloaded binaries now include the frp-panel (frpp) client.
CREATE TABLE t_frpcd_versions_new (
  id TEXT CONSTRAINT pk_t_frpcd_versions PRIMARY KEY,
  github_release_id INTEGER NOT NULL,
  github_asset_id INTEGER NOT NULL,
  github_created_at TEXT NOT NULL,
  name TEXT NOT NULL,
  asset_name TEXT NOT NULL,
  version_download_count INTEGER NOT NULL DEFAULT 0
    CHECK (version_download_count >= 0),
  asset_download_count INTEGER NOT NULL DEFAULT 0
    CHECK (asset_download_count >= 0),
  browser_download_url TEXT NOT NULL,
  downloaded INTEGER NOT NULL DEFAULT 1
    CHECK (downloaded IN (0, 1)),
  local_path TEXT,
  size TEXT NOT NULL DEFAULT '',
  provider TEXT NOT NULL DEFAULT 'frpc'
    CHECK (provider IN ('frpc', 'cloudflared', 'frp-panel'))
);

INSERT INTO t_frpcd_versions_new (
  id, github_release_id, github_asset_id, github_created_at, name, asset_name,
  version_download_count, asset_download_count, browser_download_url,
  downloaded, local_path, size, provider
)
SELECT id, github_release_id, github_asset_id, github_created_at, name, asset_name,
  version_download_count, asset_download_count, browser_download_url,
  downloaded, local_path, size, provider
FROM t_frpcd_versions;

DROP TABLE t_frpcd_versions;

ALTER TABLE t_frpcd_versions_new RENAME TO t_frpcd_versions;

CREATE UNIQUE INDEX IF NOT EXISTS uq_t_frpcd_versions_github_release_id
  ON t_frpcd_versions (github_release_id);
