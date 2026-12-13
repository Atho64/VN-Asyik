-- 0043_remove_onscripter_artemis.sql
--
-- The ONScripter and Artemis runners are removed. On desktop those games are
-- ordinary executables, so their mappings become Native; on Android the
-- player app is just a custom runner, so package mappings become Custom.
-- A package name has dots but no path separator, drive colon, space, or
-- .exe suffix; anything else is treated as a desktop path.
UPDATE game_executables
SET runner_kind = 'custom'
WHERE runner_kind IN ('onscripter', 'artemis')
  AND exe_path IS NOT NULL
  AND exe_path LIKE '%.%'
  AND exe_path NOT LIKE '%/%'
  AND exe_path NOT LIKE '%\%'
  AND exe_path NOT LIKE '%:%'
  AND exe_path NOT LIKE '% %'
  AND exe_path NOT LIKE '%.exe';
UPDATE game_executables
SET runner_kind = 'native'
WHERE runner_kind IN ('onscripter', 'artemis');
