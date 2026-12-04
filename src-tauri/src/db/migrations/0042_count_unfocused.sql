-- 0042_count_unfocused.sql
--
-- A setting for users who want unfocused time counted as playtime: the game
-- is open but another window is in front. Default 0 (off): the tracker keeps
-- ignoring unfocused gaps unless the user opts in, so existing sessions are
-- unaffected.
ALTER TABLE afk_settings ADD COLUMN count_unfocused INTEGER NOT NULL DEFAULT 0;
