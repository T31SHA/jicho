//! SQLite persistence for approvals and the append-only audit trail.
//!
//! Pending approvals are deferred on startup because ApprovalEngine has no API
//! for restoring a pending request. No approval is resumed or allowed silently.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::approvals::{ApprovalEngine, ApprovalReq, RejectReason, RemoteDecision, Resolution, Risk, Scope};

const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("migrations/001_init.sql"))];
const ZERO_HASH: [u8; 32] = [0; 32];

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::initialize(conn)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Self::initialize(conn)
    }

    fn initialize(conn: Connection) -> rusqlite::Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let latest = MIGRATIONS.last().map(|m| m.0).unwrap_or(0);
        if version > latest {
            return Err(rusqlite::Error::InvalidQuery);
        }
        for (number, sql) in MIGRATIONS.iter().filter(|(number, _)| *number > version) {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.execute_batch(&format!("PRAGMA user_version={number}"))?;
            tx.commit()?;
        }
        Ok(Self { conn })
    }

    /// Verify every row and return the number of verified entries.
    pub fn verify_audit(&self) -> Result<usize, (i64, String)> {
        let mut statement = self.conn.prepare("SELECT seq, ts, actor, agent, session_id, action, target, risk, decision, decided_by, prev_hash, hash FROM audit_log ORDER BY seq")
            .map_err(|e| (0, e.to_string()))?;
        let rows = statement
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<Vec<u8>>>(10)?,
                    r.get::<_, Vec<u8>>(11)?,
                ))
            })
            .map_err(|e| (0, e.to_string()))?;
        let mut previous = ZERO_HASH.to_vec();
        let mut expected_seq = 1;
        let mut count = 0usize;
        for row in rows {
            let (seq, ts, actor, agent, session, action, target, risk, decision, decided_by, prev_hash, hash) =
                row.map_err(|e| (expected_seq, e.to_string()))?;
            if seq != expected_seq {
                return Err((seq, "audit sequence has a gap or was reordered".into()));
            }
            if prev_hash.as_deref() != Some(previous.as_slice()) {
                return Err((seq, "previous hash does not match".into()));
            }
            let canonical = serde_json::to_vec(&json!({"ts":ts,"actor":actor,"agent":agent,"session_id":session,"action":action,"target":target,"risk":risk,"decision":decision,"decided_by":decided_by})).unwrap();
            let mut digest = Sha256::new();
            digest.update(&previous);
            digest.update(canonical);
            let expected = digest.finalize().to_vec();
            if hash != expected {
                return Err((seq, "row hash does not match".into()));
            }
            previous = hash;
            count += 1;
            expected_seq += 1;
        }
        let total: i64 = self
            .conn
            .query_row("SELECT count(*) FROM audit_log", [], |r| r.get(0))
            .map_err(|e| (expected_seq, e.to_string()))?;
        if usize::try_from(total).ok() != Some(count) {
            return Err((expected_seq, "audit row was deleted".into()));
        }
        Ok(count)
    }

    fn audit(&self, ts: i64, action: &str, target: &str, risk: &str, decision: &str, decided_by: Option<&str>) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        audit_tx(&tx, ts, action, target, risk, decision, decided_by)?;
        tx.commit()
    }
}

fn audit_tx(
    tx: &Transaction<'_>,
    ts: i64,
    action: &str,
    target: &str,
    risk: &str,
    decision: &str,
    decided_by: Option<&str>,
) -> rusqlite::Result<()> {
    let previous: Option<Vec<u8>> = tx
        .query_row("SELECT hash FROM audit_log ORDER BY seq DESC LIMIT 1", [], |r| r.get(0))
        .optional()?;
    let previous = previous.unwrap_or_else(|| ZERO_HASH.to_vec());
    let canonical = serde_json::to_vec(&json!({"ts":ts,"actor":"local","agent":null,"session_id":null,"action":action,"target":target,"risk":risk,"decision":decision,"decided_by":decided_by})).expect("canonical JSON");
    let mut digest = Sha256::new();
    digest.update(&previous);
    digest.update(canonical);
    let hash = digest.finalize().to_vec();
    tx.execute(
        "INSERT INTO audit_log(ts,actor,action,target,risk,decision,decided_by,prev_hash,hash) VALUES(?1,'local',?2,?3,?4,?5,?6,?7,?8)",
        params![ts, action, target, risk, decision, decided_by, previous, hash],
    )?;
    Ok(())
}

/// ApprovalEngine with durable approval and decision records.
pub struct StoredApprovals {
    pub engine: ApprovalEngine,
    pub store: Store,
}

impl StoredApprovals {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::from_store(Store::open(path)?)
    }
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::from_store(Store::open_in_memory()?)
    }
    fn from_store(store: Store) -> rusqlite::Result<Self> {
        store.conn.execute("UPDATE approvals SET status='deferred', decided_by='startup', decided_at=COALESCE(expires_at, created_at) WHERE status='pending'", [])?;
        let engine = ApprovalEngine::new();
        // No prior decision can be applied again because the decisions table is durable.
        Ok(Self { engine, store })
    }

    pub fn request(&mut self, id: impl Into<String>, input: &[u8], risk: Risk, nonce: [u8; 16], now: i64) -> ApprovalReq {
        self.request_for(id, input, risk, nonce, now, 600)
    }
    pub fn request_for(&mut self, id: impl Into<String>, input: &[u8], risk: Risk, nonce: [u8; 16], now: i64, ttl: i64) -> ApprovalReq {
        let req = self.engine.request_for(id, input, risk, nonce, now, ttl);
        self.store.conn.execute("INSERT INTO approvals(id,nonce,session_id,tool,input_digest,risk,summary,created_at,expires_at,status) VALUES(?1,?2,'','',?3,?4,'Approval request',?5,?6,'pending')", params![req.id, hex_decode(&req.nonce_hex), hex_decode(&req.input_digest_hex), risk_name(risk), req.created_at, req.expires_at]).expect("persist approval");
        self.store
            .audit(now, "request", &req.id, risk_name(risk), "pending", None)
            .expect("audit request");
        req
    }
    pub fn resolve_local(&mut self, id: &str, allow: bool, scope: Scope, now: i64) -> Result<Resolution, RejectReason> {
        let resolution = self.engine.resolve_local(id, allow, scope, now)?;
        persist_resolution(&self.store, id, &resolution, now, "local")?;
        Ok(resolution)
    }
    pub fn resolve_remote(&mut self, decision: &RemoteDecision, now: i64) -> Result<Resolution, RejectReason> {
        let already_used: bool = self
            .store
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM decisions WHERE approval_id=?1)",
                [&decision.approval_id],
                |r| r.get(0),
            )
            .unwrap_or(true);
        if already_used {
            return Err(RejectReason::AlreadyResolved);
        }
        let result = self.engine.resolve_remote(decision, now);
        match result {
            Ok(resolution) => {
                let tx = self.store.conn.unchecked_transaction().map_err(|_| RejectReason::AlreadyResolved)?;
                let insert = tx.execute(
                    "INSERT INTO decisions(approval_id,device_id,sig,raw,received_at) VALUES(?1,?2,?3,?4,?5)",
                    params![decision.approval_id, decision.device_id, decision.sig, decision.canonical(), now],
                );
                if insert.is_err() {
                    return Err(RejectReason::AlreadyResolved);
                }
                update_status_tx(&tx, &decision.approval_id, &resolution, now, &decision.device_id)
                    .map_err(|_| RejectReason::AlreadyResolved)?;
                audit_tx(
                    &tx,
                    now,
                    "resolution",
                    &decision.approval_id,
                    "",
                    status_name(&resolution),
                    Some(&decision.device_id),
                )
                .map_err(|_| RejectReason::AlreadyResolved)?;
                tx.commit().map_err(|_| RejectReason::AlreadyResolved)?;
                Ok(resolution)
            }
            Err(reason) => {
                let _ = self.store.audit(
                    now,
                    "rejected_remote_decision",
                    &decision.approval_id,
                    "",
                    &format!("rejected:{reason:?}"),
                    Some(&decision.device_id),
                );
                Err(reason)
            }
        }
    }
    pub fn expire_due(&mut self, now: i64) -> Vec<(String, Resolution)> {
        let expired = self.engine.expire_due(now);
        for (id, resolution) in &expired {
            let _ = persist_resolution(&self.store, id, resolution, now, "expiry");
        }
        expired
    }
}

fn persist_resolution(store: &Store, id: &str, resolution: &Resolution, now: i64, actor: &str) -> Result<(), RejectReason> {
    let tx = store.conn.unchecked_transaction().map_err(|_| RejectReason::AlreadyResolved)?;
    update_status_tx(&tx, id, resolution, now, actor).map_err(|_| RejectReason::AlreadyResolved)?;
    audit_tx(&tx, now, "resolution", id, "", status_name(resolution), Some(actor)).map_err(|_| RejectReason::AlreadyResolved)?;
    tx.commit().map_err(|_| RejectReason::AlreadyResolved)
}
fn update_status_tx(tx: &Transaction<'_>, id: &str, resolution: &Resolution, now: i64, actor: &str) -> rusqlite::Result<()> {
    let (status, scope) = match resolution {
        Resolution::Allowed { scope } => (
            "allowed",
            Some(match scope {
                Scope::Once => "once",
                Scope::Session => "session",
            }),
        ),
        Resolution::Denied => ("denied", None),
        Resolution::Deferred => ("deferred", None),
    };
    tx.execute(
        "UPDATE approvals SET status=?2,decided_by=?3,decided_at=?4,scope=?5 WHERE id=?1 AND status='pending'",
        params![id, status, actor, now, scope],
    )?;
    Ok(())
}
fn status_name(r: &Resolution) -> &'static str {
    match r {
        Resolution::Allowed { .. } => "allowed",
        Resolution::Denied => "denied",
        Resolution::Deferred => "deferred",
    }
}
fn risk_name(r: Risk) -> &'static str {
    match r {
        Risk::Read => "read",
        Risk::Write => "write",
        Risk::Exec => "exec",
        Risk::Network => "network",
        Risk::Destructive => "destructive",
        Risk::Secret => "secret",
    }
}
fn hex_decode(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "jicho-store-{}.db",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ))
    }

    #[test]
    fn migration_wal_reopen_and_newer_version() {
        let path = path();
        {
            let store = Store::open(&path).unwrap();
            let wal: String = store.conn.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
            assert_eq!(wal.to_lowercase(), "wal");
            let tables: i64 = store
                .conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='approvals'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(tables, 1);
        }
        Store::open(&path).unwrap();
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", 99).unwrap();
        }
        assert!(Store::open(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn decision_is_single_use_across_reopen_and_expiry_is_deferred() {
        let path = path();
        let request = {
            let mut saved = StoredApprovals::open(&path).unwrap();
            let req = saved.request("approval", b"safe input", Risk::Read, [7; 16], 100);
            saved.resolve_local("approval", true, Scope::Once, 101).unwrap();
            req
        };
        let mut saved = StoredApprovals::open(&path).unwrap();
        let status: String = saved
            .store
            .conn
            .query_row("SELECT status FROM approvals WHERE id=?1", [&request.id], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "allowed");
        saved
            .store
            .conn
            .execute(
                "INSERT INTO decisions(approval_id,raw,received_at) VALUES(?1,x'00',102)",
                [&request.id],
            )
            .unwrap();
        let replay = RemoteDecision {
            approval_id: request.id.clone(),
            nonce_hex: request.nonce_hex.clone(),
            decision: "allow".into(),
            scope: Scope::Once,
            device_id: "device".into(),
            input_digest_hex: request.input_digest_hex.clone(),
            sig: vec![],
        };
        assert_eq!(saved.resolve_remote(&replay, 103).unwrap_err(), RejectReason::AlreadyResolved);
        let req = saved.store.conn.execute("INSERT INTO approvals(id,nonce,session_id,tool,input_digest,risk,summary,created_at,expires_at,status) VALUES('expired',zeroblob(16),'','','','read','',1,2,'pending')", []).unwrap();
        assert_eq!(req, 1);
        drop(saved);
        let saved = StoredApprovals::open(&path).unwrap();
        let status: String = saved
            .store
            .conn
            .query_row("SELECT status FROM approvals WHERE id='expired'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "deferred");
        assert_eq!(saved.store.verify_audit().unwrap(), 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn audit_detects_modified_and_deleted_rows() {
        let store = Store::open_in_memory().unwrap();
        store.audit(1, "request", "a", "read", "pending", None).unwrap();
        store.audit(2, "resolution", "a", "read", "denied", Some("local")).unwrap();
        assert_eq!(store.verify_audit().unwrap(), 2);
        store.conn.execute("UPDATE audit_log SET target='changed' WHERE seq=1", []).unwrap();
        assert!(store.verify_audit().is_err());
        store.conn.execute("DELETE FROM audit_log WHERE seq=1", []).unwrap();
        assert!(store.verify_audit().is_err());
    }
}
