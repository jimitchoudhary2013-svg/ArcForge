-- GameDeck initial schema.
-- Timestamps are unix epoch seconds (INTEGER). Booleans are 0/1 INTEGERs.
-- Note: `PRAGMA foreign_keys` is set per-connection in Rust, not here, because
-- sqlx runs each migration inside a transaction and the pragma is a no-op there.

CREATE TABLE games (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    title           TEXT    NOT NULL,
    -- Lowercased, article-stripped title used for sorting and fuzzy search.
    sort_title      TEXT    NOT NULL DEFAULT '',
    -- 'manual' | 'scan' | 'steam' | 'epic' | 'gog' | 'xbox' | 'ea'
    source          TEXT    NOT NULL DEFAULT 'manual',
    -- Steam appid / Epic catalog item id / etc. Null for manual entries.
    source_app_id   TEXT,
    install_path    TEXT,
    install_size    INTEGER,
    -- Single source of truth for which executable launches. FK is set after the
    -- executable rows exist, so it is nullable.
    primary_exe_id  INTEGER REFERENCES game_executables(id) ON DELETE SET NULL,
    launch_args     TEXT    NOT NULL DEFAULT '',
    working_dir     TEXT,
    run_as_admin    INTEGER NOT NULL DEFAULT 0,
    pre_launch_cmd  TEXT,
    post_exit_cmd   TEXT,
    cover_path      TEXT,
    hero_path       TEXT,
    hidden          INTEGER NOT NULL DEFAULT 0,
    last_played_at  INTEGER,
    launch_count    INTEGER NOT NULL DEFAULT 0,
    added_at        INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE INDEX idx_games_sort_title  ON games(sort_title);
CREATE INDEX idx_games_last_played ON games(last_played_at DESC);
CREATE INDEX idx_games_source      ON games(source);
CREATE UNIQUE INDEX idx_games_source_app
    ON games(source, source_app_id) WHERE source_app_id IS NOT NULL;

-- Every candidate executable found for a game. The scanner ranks these and the
-- detail panel lets the user switch which one is primary.
CREATE TABLE game_executables (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    path        TEXT    NOT NULL,
    file_size   INTEGER,
    -- Higher is a better guess at "this is the real game binary".
    rank_score  REAL    NOT NULL DEFAULT 0,
    -- Human-readable explanation of the score, shown in the exe picker.
    rank_reason TEXT    NOT NULL DEFAULT '',
    detected_by TEXT    NOT NULL DEFAULT 'manual',
    UNIQUE(game_id, path)
);

CREATE INDEX idx_exe_game ON game_executables(game_id);

-- One row per launch. Total playtime is SUM(duration_s); this keeps per-day and
-- per-week stats available without a schema change.
CREATE TABLE play_sessions (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    exe_path     TEXT    NOT NULL DEFAULT '',
    started_at   INTEGER NOT NULL,
    ended_at     INTEGER,
    duration_s   INTEGER,
    exit_code    INTEGER,
    -- 'exited' | 'force_quit' | 'orphaned' (app closed while game ran)
    ended_reason TEXT
);

CREATE INDEX idx_sessions_game  ON play_sessions(game_id);
CREATE INDEX idx_sessions_start ON play_sessions(started_at DESC);
CREATE INDEX idx_sessions_open  ON play_sessions(game_id) WHERE ended_at IS NULL;

CREATE TABLE tags (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT    NOT NULL COLLATE NOCASE UNIQUE
);

CREATE TABLE game_tags (
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    tag_id  INTEGER NOT NULL REFERENCES tags(id)  ON DELETE CASCADE,
    PRIMARY KEY (game_id, tag_id)
);

CREATE INDEX idx_game_tags_tag ON game_tags(tag_id);

CREATE TABLE scan_folders (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    path      TEXT    NOT NULL UNIQUE,
    max_depth INTEGER NOT NULL DEFAULT 4,
    enabled   INTEGER NOT NULL DEFAULT 1,
    added_at  INTEGER NOT NULL
);

CREATE TABLE remote_hosts (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT    NOT NULL,
    address      TEXT    NOT NULL,
    port         INTEGER,
    paired       INTEGER NOT NULL DEFAULT 0,
    -- Per-host Moonlight stream settings (resolution, fps, bitrate, hdr, ...).
    prefs_json   TEXT    NOT NULL DEFAULT '{}',
    last_seen_at INTEGER,
    added_at     INTEGER NOT NULL,
    UNIQUE(address, port)
);

CREATE TABLE remote_apps (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id         INTEGER NOT NULL REFERENCES remote_hosts(id) ON DELETE CASCADE,
    app_name        TEXT    NOT NULL,
    app_id          TEXT,
    -- Cover-art reuse: links a remote app to a local library entry by title.
    matched_game_id INTEGER REFERENCES games(id) ON DELETE SET NULL,
    last_seen_at    INTEGER,
    UNIQUE(host_id, app_name)
);

CREATE INDEX idx_remote_apps_host ON remote_apps(host_id);

-- Which library games have been published to the local Sunshine instance.
CREATE TABLE sunshine_links (
    game_id           INTEGER PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    sunshine_app_name TEXT    NOT NULL,
    -- 'api' | 'file' — how the entry was last written, for diagnostics.
    write_path        TEXT    NOT NULL DEFAULT 'api',
    synced_at         INTEGER NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
