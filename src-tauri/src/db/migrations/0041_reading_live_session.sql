-- A note written while a session is still running cannot reference play_sessions yet:
-- that row only exists once the session is promoted. The id is kept here, without a
-- foreign key, and the note is linked when the session is promoted.
ALTER TABLE reading_entries ADD COLUMN live_session_id TEXT;
CREATE INDEX idx_reading_entries_live_session ON reading_entries(live_session_id) WHERE live_session_id IS NOT NULL AND session_id IS NULL;
