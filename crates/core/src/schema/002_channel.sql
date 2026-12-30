-- Reference folders: one kind of video of a channel, with everything learned from its examples.
CREATE TABLE folders(id TEXT PRIMARY KEY, name TEXT NOT NULL, data TEXT NOT NULL, created_at INTEGER NOT NULL);
ALTER TABLE media ADD COLUMN folder_id TEXT;
ALTER TABLE media ADD COLUMN page TEXT;           -- title, description and cover of the page it came from

-- Title, description, chapters and cover pictures of a project.
CREATE TABLE packages(project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE, data TEXT NOT NULL, updated_at INTEGER NOT NULL);

-- Connected YouTube channels. Their tokens are kept by the operating system, not here.
CREATE TABLE accounts(id TEXT PRIMARY KEY, name TEXT NOT NULL, data TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE publications(
  id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  status TEXT NOT NULL,            -- review | queued | uploading | uploaded | failed
  privacy TEXT NOT NULL,           -- public | unlisted | private
  publish_at INTEGER,              -- ms; null = as soon as it is uploaded
  video_id TEXT, error TEXT, created_at INTEGER NOT NULL
);
CREATE INDEX publications_time ON publications(account_id, publish_at);

-- Stream channels whose finished recordings are edited automatically.
CREATE TABLE watches(id TEXT PRIMARY KEY, data TEXT NOT NULL, checked_at INTEGER NOT NULL DEFAULT 0, error TEXT, created_at INTEGER NOT NULL);
CREATE TABLE watch_items(
  watch_id TEXT NOT NULL REFERENCES watches(id) ON DELETE CASCADE, key TEXT NOT NULL,
  title TEXT NOT NULL, url TEXT NOT NULL, alt TEXT NOT NULL DEFAULT '', duration REAL NOT NULL,
  started_at INTEGER, status TEXT NOT NULL,   -- waiting | skipped | started
  job_id TEXT, seen_at INTEGER NOT NULL, PRIMARY KEY(watch_id, key)
) WITHOUT ROWID;
