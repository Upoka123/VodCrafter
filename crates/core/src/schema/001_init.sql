CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE feed(seq INTEGER PRIMARY KEY AUTOINCREMENT, topic TEXT NOT NULL, ref TEXT NOT NULL);

CREATE TABLE media(
  id TEXT PRIMARY KEY, path TEXT NOT NULL, name TEXT NOT NULL,
  kind TEXT NOT NULL,              -- video | audio | image
  role TEXT NOT NULL,              -- vod | reference | asset
  probe TEXT NOT NULL, duration INTEGER NOT NULL, size INTEGER NOT NULL,
  origin TEXT, proxy TEXT, summary TEXT,
  created_at INTEGER NOT NULL
);

CREATE TABLE projects(
  id TEXT PRIMARY KEY, name TEXT NOT NULL,
  media_id TEXT REFERENCES media(id) ON DELETE SET NULL,
  concept_id TEXT, timeline TEXT NOT NULL,
  revision INTEGER NOT NULL DEFAULT 1, cursor INTEGER NOT NULL DEFAULT 0,
  last_export TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE history(
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL, label TEXT NOT NULL, author TEXT NOT NULL, data BLOB NOT NULL, at INTEGER NOT NULL,
  PRIMARY KEY(project_id, seq)
) WITHOUT ROWID;
CREATE TABLE chat(
  id INTEGER PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  role TEXT NOT NULL, content TEXT NOT NULL, at INTEGER NOT NULL
);

CREATE TABLE jobs(
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, title TEXT NOT NULL, payload TEXT NOT NULL,
  resource TEXT NOT NULL,          -- gpu | cpu | net : one running job per resource
  status TEXT NOT NULL DEFAULT 'queued',
  progress REAL NOT NULL DEFAULT 0, message TEXT NOT NULL DEFAULT '',
  result TEXT, error TEXT, cancel INTEGER NOT NULL DEFAULT 0, attempts INTEGER NOT NULL DEFAULT 0,
  worker TEXT, heartbeat INTEGER, media_id TEXT, project_id TEXT,
  created_at INTEGER NOT NULL, started_at INTEGER, finished_at INTEGER
);
CREATE INDEX jobs_status ON jobs(status, created_at);

-- Analysis. Every stage is recorded per segment so interrupted work resumes where it stopped.
CREATE TABLE stage_done(
  media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  stage TEXT NOT NULL, idx INTEGER NOT NULL, data TEXT, PRIMARY KEY(media_id, stage, idx)
) WITHOUT ROWID;
CREATE TABLE utterances(
  id INTEGER PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL, text TEXT NOT NULL, words TEXT NOT NULL,
  lang TEXT, confidence REAL, speaker INTEGER, voice BLOB
);
CREATE INDEX utt_time ON utterances(media_id, start);
CREATE VIRTUAL TABLE utterances_fts USING fts5(text, content='utterances', content_rowid='id', tokenize="unicode61 remove_diacritics 2");
CREATE TRIGGER utt_ai AFTER INSERT ON utterances BEGIN INSERT INTO utterances_fts(rowid, text) VALUES (new.id, new.text); END;
CREATE TRIGGER utt_ad AFTER DELETE ON utterances BEGIN INSERT INTO utterances_fts(utterances_fts, rowid, text) VALUES('delete', old.id, old.text); END;
CREATE TABLE speakers(media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, idx INTEGER NOT NULL, name TEXT, seconds REAL, PRIMARY KEY(media_id, idx));

CREATE TABLE sounds(
  media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL, label TEXT NOT NULL, score REAL NOT NULL
);
CREATE INDEX sounds_time ON sounds(media_id, start);
CREATE TABLE loudness(media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, idx INTEGER NOT NULL, hop INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY(media_id, idx));
CREATE TABLE frames(
  id INTEGER PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  t INTEGER NOT NULL, path TEXT NOT NULL, change REAL NOT NULL, tags TEXT NOT NULL,
  ocr TEXT NOT NULL DEFAULT '', faces TEXT NOT NULL DEFAULT '[]', embedding BLOB
);
CREATE INDEX frames_time ON frames(media_id, t);
CREATE TABLE scenes(media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE, t INTEGER NOT NULL, score REAL NOT NULL);
CREATE INDEX scenes_time ON scenes(media_id, t);
CREATE TABLE chunks(
  id INTEGER PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL, text TEXT NOT NULL, embedding BLOB
);
CREATE INDEX chunks_time ON chunks(media_id, start);

CREATE TABLE events(
  id TEXT PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  start INTEGER NOT NULL, "end" INTEGER NOT NULL, category TEXT NOT NULL, title TEXT NOT NULL,
  description TEXT NOT NULL, importance REAL NOT NULL, confidence REAL NOT NULL, emotion TEXT,
  entities TEXT NOT NULL DEFAULT '[]', evidence TEXT NOT NULL DEFAULT '{}', source TEXT NOT NULL, embedding BLOB
);
CREATE INDEX events_time ON events(media_id, start);
CREATE TABLE event_links(
  media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  src TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE, dst TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE,
  kind TEXT NOT NULL, reason TEXT NOT NULL DEFAULT '', confidence REAL NOT NULL, PRIMARY KEY(src, dst, kind)
);
CREATE TABLE stories(
  id TEXT PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  title TEXT NOT NULL, summary TEXT NOT NULL, score REAL NOT NULL
);
CREATE TABLE story_events(
  story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE, event_id TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE,
  role TEXT NOT NULL, ord INTEGER NOT NULL, PRIMARY KEY(story_id, event_id)
);
CREATE TABLE concepts(
  id TEXT PRIMARY KEY, media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  title TEXT NOT NULL, data TEXT NOT NULL, score REAL NOT NULL, status TEXT NOT NULL DEFAULT 'proposed',
  project_id TEXT, created_at INTEGER NOT NULL
);
CREATE TABLE styles(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, data TEXT NOT NULL, sources TEXT NOT NULL DEFAULT '[]', created_at INTEGER NOT NULL
);
CREATE TABLE exports(
  id TEXT PRIMARY KEY, project_id TEXT REFERENCES projects(id) ON DELETE SET NULL, name TEXT NOT NULL,
  path TEXT NOT NULL, settings TEXT NOT NULL, report TEXT, created_at INTEGER NOT NULL
);
