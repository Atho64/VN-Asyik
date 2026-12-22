-- User-curated collections of visual novels.
CREATE TABLE IF NOT EXISTS collections (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    pinned      INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    position    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    device_id   TEXT NOT NULL,
    deleted     INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_collections_order
    ON collections(pinned DESC, position ASC, name COLLATE NOCASE ASC)
    WHERE deleted = 0;

-- Explicit membership. Soft-deleted games or collections hide the row from
-- views; the row itself is never silently rewritten.
CREATE TABLE IF NOT EXISTS collection_items (
    id            TEXT PRIMARY KEY NOT NULL,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    game_id       TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    position      INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    device_id     TEXT NOT NULL,
    deleted       INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1))
);

-- One live membership per pair, enforced locally; sync dedupe handles peers.
CREATE UNIQUE INDEX IF NOT EXISTS idx_collection_items_pair
    ON collection_items(collection_id, game_id)
    WHERE deleted = 0;

CREATE INDEX IF NOT EXISTS idx_collection_items_game
    ON collection_items(game_id)
    WHERE deleted = 0;
