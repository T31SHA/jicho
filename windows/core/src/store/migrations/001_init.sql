CREATE TABLE sessions (id TEXT PRIMARY KEY, agent TEXT NOT NULL, agent_version TEXT, cwd TEXT, project TEXT,
  branch TEXT, parent_id TEXT, pid INTEGER, exe TEXT, state TEXT NOT NULL, started_at INTEGER, last_event_at INTEGER);
CREATE TABLE events (id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id), ts INTEGER NOT NULL,
  kind TEXT NOT NULL, body BLOB NOT NULL /* canonical JSON, redacted */);
CREATE INDEX events_session_ts ON events(session_id, ts);
CREATE TABLE approvals (id TEXT PRIMARY KEY, nonce BLOB NOT NULL, session_id TEXT NOT NULL, tool TEXT NOT NULL,
  input_digest BLOB NOT NULL, risk TEXT NOT NULL, summary TEXT NOT NULL, created_at INTEGER, expires_at INTEGER,
  status TEXT NOT NULL CHECK(status IN ('pending','allowed','denied','deferred','expired','withdrawn')),
  decided_by TEXT, decided_at INTEGER, scope TEXT);
CREATE TABLE decisions (approval_id TEXT PRIMARY KEY REFERENCES approvals(id), device_id TEXT, sig BLOB,
  raw BLOB NOT NULL, received_at INTEGER NOT NULL);
CREATE TABLE devices (id TEXT PRIMARY KEY, name TEXT, platform TEXT, pub_p256 BLOB NOT NULL, pub_p256_low BLOB,
  kdev_ref TEXT NOT NULL /* keystore handle */, push_token_enc BLOB, created_at INTEGER, last_seen INTEGER, revoked_at INTEGER);
CREATE TABLE policy_rules (id TEXT PRIMARY KEY, scope TEXT /* global|agent:<k>|project:<path> */, effect TEXT
  CHECK(effect IN ('allow','ask','deny')), pattern TEXT NOT NULL, created_by TEXT, created_at INTEGER, expires_at INTEGER);
CREATE TABLE audit_log (seq INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER, actor TEXT, agent TEXT, session_id TEXT,
  action TEXT, target TEXT, risk TEXT, decision TEXT, decided_by TEXT, prev_hash BLOB, hash BLOB NOT NULL);
CREATE TABLE spend_ledger (id INTEGER PRIMARY KEY, ts INTEGER, provider TEXT, key_label TEXT, agent TEXT, model TEXT,
  input_tokens INTEGER, output_tokens INTEGER, cached_tokens INTEGER, cost_micros INTEGER);
CREATE TABLE spend_caps (scope TEXT, period TEXT CHECK(period IN ('day','month')), limit_micros INTEGER, PRIMARY KEY(scope, period));
-- later: notes, meetings, calendar_events, cloud_jobs
