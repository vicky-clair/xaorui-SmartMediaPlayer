-- Allow 'jellyfin' as a media server type (ADR-0002)

CREATE TABLE media_servers_v2 (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    server_type TEXT NOT NULL CHECK (server_type IN ('emby', 'plex', 'jellyfin')),
    base_url TEXT NOT NULL,
    external_server_id TEXT,
    server_version TEXT,
    user_id TEXT,
    username TEXT,
    encrypted_token TEXT NOT NULL,
    client_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

INSERT INTO media_servers_v2 (
    id, name, server_type, base_url, external_server_id, server_version,
    user_id, username, encrypted_token, client_id, created_at, updated_at
)
SELECT
    id, name, server_type, base_url, external_server_id, server_version,
    user_id, username, encrypted_token, client_id, created_at, updated_at
FROM media_servers;

DROP TABLE media_servers;
ALTER TABLE media_servers_v2 RENAME TO media_servers;
