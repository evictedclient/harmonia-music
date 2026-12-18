-- Sync mode, chosen playback device and the server music library.

ALTER TABLE sync_state ADD COLUMN sync_enabled INTEGER NOT NULL DEFAULT 1;
ALTER TABLE sync_state ADD COLUMN playback_device_id TEXT;

CREATE TABLE IF NOT EXISTS library_tracks (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    artist TEXT NOT NULL DEFAULT '',
    album TEXT NOT NULL DEFAULT '',
    file_name TEXT NOT NULL,
    format TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    sample_rate INTEGER NOT NULL,
    visualizer_fps INTEGER NOT NULL DEFAULT 30,
    visualizer_frames INTEGER NOT NULL DEFAULT 0,
    uploaded_by_device_id TEXT,
    uploaded_by_device_name TEXT,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_library_tracks_account
    ON library_tracks(account_id, created_at DESC);
