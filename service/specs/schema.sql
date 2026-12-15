-- The only thing the service keeps: which commands Discord was last told
-- about, so it registers them once and not on every visit. Nothing here is
-- about any person or computer.
CREATE TABLE IF NOT EXISTS meta (
  name  TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
