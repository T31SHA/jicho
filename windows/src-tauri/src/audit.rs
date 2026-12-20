// Append-only decision log. Each line's hash is SHA-256 of the previous hash
// and the canonical JSON of that decision. Editing a line, reordering lines,
// or removing a line that a later line still points at fails the check.
// Cutting off the end leaves the earlier lines consistent. The same user can
// still replace the whole file; this only makes that visible.
//
// A line stores when, where the click came from (the island or the phone), the
// request id and allow or deny. It does not store the command.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::{log, platform};

const MAX_BYTES: usize = 2_000_000;
const GENESIS: [u8; 32] = [0u8; 32];

/// One append at a time. Two decisions, from the island and a phone, must not
/// each read the same tip and then write a sibling line.
static APPEND_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    approval_id: String,
    at_ms: i64,
    decision: String,
    hash: String,
    prev: String,
    source: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRow { pub at_ms: i64, pub source: String, pub approval_id: String, pub decision: String }

pub fn recent(limit: usize) -> Result<Vec<AuditRow>, String> {
    recent_file(&path(), limit)
}

fn recent_file(path: &Path, limit: usize) -> Result<Vec<AuditRow>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.to_string()),
    };
    let mut rows = Vec::new();
    for line in lines(&text)? {
        let row: Stored = serde_json::from_str(&line).map_err(|_| "audit log contains an invalid row".to_string())?;
        rows.push(AuditRow { at_ms: row.at_ms, source: row.source, approval_id: row.approval_id, decision: row.decision });
    }
    rows.reverse();
    rows.truncate(limit.min(500));
    Ok(rows)
}

/// Records one allow or deny. A problem here is logged and does not stop the decision.
/// A tampered or full log is also returned so the caller can show it.
pub fn record(source: &str, approval_id: &str, decision: &str) -> Result<(), String> {
    let result = append_at(&path(), source, approval_id, decision, now_ms());
    if let Err(ref err) = result {
        log::line(format!("audit log: {err}"));
    }
    result
}

/// Tampered and full logs are shown on the island. Other write problems stay in the log.
pub fn shown_to_the_user(err: &str) -> bool {
    err.contains("full")
        || err.contains("was changed")
        || err.contains("does not follow")
        || err.contains("not a decision")
        || err.contains("not text")
        || err.contains("bad")
}

pub fn path() -> PathBuf {
    platform::local_dir().join("audit.jsonl")
}

pub fn append_at(path: &Path, source: &str, approval_id: &str, decision: &str, at_ms: i64) -> Result<(), String> {
    let _guard = APPEND_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    append_locked(path, source, approval_id, decision, at_ms)
}

fn append_locked(path: &Path, source: &str, approval_id: &str, decision: &str, at_ms: i64) -> Result<(), String> {
    let decision = match decision {
        "allow" | "always" => "allow",
        "deny" => "deny",
        _ => return Err("decision is not allow or deny".into()),
    };
    if source != "island" && source != "phone" {
        return Err("unknown source".into());
    }
    if !valid_id(approval_id) {
        return Err("request id is not a plain id".into());
    }
    let (text, prev) = load(path)?;
    let canonical = canonical(approval_id, at_ms, decision, source);
    let hash = chain_hash(&prev, &canonical);
    let line = json!({
        "approval_id": approval_id,
        "at_ms": at_ms,
        "decision": decision,
        "hash": hex(&hash),
        "prev": hex(&prev),
        "source": source,
    });
    let encoded = serde_json::to_string(&line).map_err(|e| e.to_string())?;
    if text.len() + encoded.len() + 1 > MAX_BYTES {
        return Err("audit log is full".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
    file.write_all(encoded.as_bytes()).map_err(|e| e.to_string())?;
    file.write_all(b"\n").map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(())
}

/// Hidden `audit verify` on the app binary. Anything else starts the window.
pub fn wants_verify(args: &[String]) -> bool {
    args.len() == 2 && args[0] == "audit" && args[1] == "verify"
}

/// Checks only `path` (the Windows and Linux `audit.jsonl`). A changed or removed
/// row names its line. A truncated tail still checks out: the tip is not stored elsewhere.
pub fn verify_file(path: &Path) -> Result<String, String> {
    let shown = path.display().to_string();
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(format!(
                "{shown}: this file is not there yet. audit verify checks only this file. A truncated tail is not detected."
            ));
        }
        Err(err) => return Err(format!("{shown}: {err}. audit verify checks only this file.")),
    };
    match verify(&text) {
        Ok(n) => Ok(format!(
            "{shown}: {n} lines check out. audit verify checks only this file. A truncated tail is not detected."
        )),
        Err(err) => Err(format!("{shown}: {err}. audit verify checks only this file.")),
    }
}

/// Prints the check of this computer's audit log and returns the process status.
pub fn print_verify() -> i32 {
    let path = path();
    match verify_file(&path) {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    }
}

/// How many lines check out. An empty file is a valid empty chain.
pub fn verify(text: &str) -> Result<usize, String> {
    let mut prev = GENESIS;
    let mut count = 0;
    for (index, line) in lines(text)?.into_iter().enumerate() {
        let stored: Stored = serde_json::from_str(&line).map_err(|_| format!("line {} is not a decision", index + 1))?;
        let stated_prev = decode_hex(&stored.prev).ok_or_else(|| format!("line {} has a bad previous hash", index + 1))?;
        if stated_prev != prev {
            return Err(format!(
                "line {} does not follow the one before it: a row before it was removed or moved",
                index + 1
            ));
        }
        if stored.decision != "allow" && stored.decision != "deny" {
            return Err(format!("line {} is not allow or deny", index + 1));
        }
        if stored.source != "island" && stored.source != "phone" {
            return Err(format!("line {} has an unknown source", index + 1));
        }
        if !valid_id(&stored.approval_id) {
            return Err(format!("line {} has a bad request id", index + 1));
        }
        let canonical = canonical(&stored.approval_id, stored.at_ms, &stored.decision, &stored.source);
        let hash = chain_hash(&prev, &canonical);
        let stated = decode_hex(&stored.hash).ok_or_else(|| format!("line {} has a bad hash", index + 1))?;
        if stated != hash {
            return Err(format!("line {} was changed", index + 1));
        }
        prev = hash;
        count += 1;
    }
    Ok(count)
}

fn load(path: &Path) -> Result<(String, [u8; 32]), String> {
    let text = match fs::read(path) {
        Ok(bytes) => {
            if bytes.len() > MAX_BYTES {
                return Err("audit log is full".into());
            }
            String::from_utf8(bytes).map_err(|_| "audit log is not text".to_string())?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), GENESIS)),
        Err(err) => return Err(err.to_string()),
    };
    let count = verify(&text)?;
    let prev = if count == 0 {
        GENESIS
    } else {
        let last = lines(&text)?.pop().unwrap();
        let stored: Stored = serde_json::from_str(&last).map_err(|_| "last line is not a decision".to_string())?;
        decode_hex(&stored.hash).ok_or_else(|| "last line has a bad hash".to_string())?
    };
    Ok((text, prev))
}

fn lines(text: &str) -> Result<Vec<String>, String> {
    let raw: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    for (index, line) in raw.iter().enumerate() {
        if line.is_empty() {
            // A trailing newline is the end of the last record, not an extra line.
            if index + 1 == raw.len() {
                continue;
            }
            return Err(format!("line {} is empty", index + 1));
        }
        out.push((*line).to_string());
    }
    Ok(out)
}

fn canonical(approval_id: &str, at_ms: i64, decision: &str, source: &str) -> Vec<u8> {
    let mut map = Map::new();
    map.insert("approval_id".into(), json!(approval_id));
    map.insert("at_ms".into(), json!(at_ms));
    map.insert("decision".into(), json!(decision));
    map.insert("source".into(), json!(source));
    serde_json::to_vec(&Value::Object(map)).expect("canonical json")
}

fn chain_hash(prev: &[u8; 32], canonical: &[u8]) -> [u8; 32] {
    let mut data = Vec::with_capacity(32 + canonical.len());
    data.extend_from_slice(prev);
    data.extend_from_slice(canonical);
    let hashed = digest(&SHA256, &data);
    let mut out = [0u8; 32];
    out.copy_from_slice(hashed.as_ref());
    out
}

fn valid_id(id: &str) -> bool {
    (1..=200).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

fn decode_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp() -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("jicho-audit-{n}"));
        fs::create_dir_all(&dir).unwrap();
        dir.join("audit.jsonl")
    }

    #[test]
    fn recent_rows_are_newest_first_and_limited_and_verify_reports_tampering() {
        let path = temp();
        append_at(&path, "island", "req-1", "allow", 1_000).unwrap();
        append_at(&path, "phone", "req-2", "deny", 2_000).unwrap();
        append_at(&path, "island", "req-3", "allow", 3_000).unwrap();
        let rows = recent_file(&path, 2).unwrap();
        assert_eq!(rows.iter().map(|r| r.at_ms).collect::<Vec<_>>(), vec![3_000, 2_000]);
        assert_eq!(verify_file(&path).unwrap().contains("3 lines check out"), true);
        let text = fs::read_to_string(&path).unwrap().replace("req-2", "req-x");
        fs::write(&path, text).unwrap();
        assert!(verify_file(&path).unwrap_err().contains("line 2 was changed"));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_chain_checks_out_until_a_line_is_changed_or_moved() {
        let path = temp();
        append_at(&path, "island", "req-1", "allow", 1_000).unwrap();
        append_at(&path, "phone", "req-2", "always", 2_000).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(verify(&text).unwrap(), 2);
        assert!(text.contains("\"decision\":\"allow\""));
        assert!(!text.contains("always"));
        assert!(text.contains("req-1"));

        let mut flipped = text.clone().into_bytes();
        let spot = flipped.iter().position(|b| *b == b'a').unwrap();
        flipped[spot] ^= 1;
        assert!(verify(&String::from_utf8(flipped).unwrap()).is_err());

        let mut parts: Vec<&str> = text.lines().collect();
        parts.swap(0, 1);
        assert!(verify(&parts.join("\n")).is_err());
        // The second line names the first line's hash, so it cannot stand alone.
        assert!(verify(parts[0]).is_err());
        // Dropping the tail leaves a prefix that still checks out. The chain does not store a tip elsewhere.
        assert_eq!(verify(parts[1]).unwrap(), 1);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_command_or_a_blank_id_is_not_written() {
        let path = temp();
        assert!(append_at(&path, "island", "req-1", "rm -rf", 1).is_err());
        assert!(append_at(&path, "island", "", "allow", 1).is_err());
        assert!(append_at(&path, "island", "has space", "allow", 1).is_err());
        assert!(append_at(&path, "cloud", "req-1", "allow", 1).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn concurrent_appends_stay_one_chain() {
        let path = temp();
        std::thread::scope(|scope| {
            for i in 0..8 {
                let path = path.clone();
                scope.spawn(move || {
                    append_at(&path, if i % 2 == 0 { "island" } else { "phone" }, &format!("req-{i}"), "allow", 1_000 + i).unwrap();
                });
            }
        });
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(verify(&text).unwrap(), 8);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_tampered_or_full_log_is_shown_and_not_extended() {
        let path = temp();
        append_at(&path, "island", "req-1", "allow", 1_000).unwrap();
        let original = fs::read_to_string(&path).unwrap();
        fs::write(&path, original.replace("allow", "deny")).unwrap();
        let err = append_at(&path, "phone", "req-2", "allow", 2_000).unwrap_err();
        assert!(shown_to_the_user(&err), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 1);

        let full = temp();
        fs::write(&full, "x".repeat(MAX_BYTES + 1)).unwrap();
        let err = append_at(&full, "island", "req-3", "deny", 3_000).unwrap_err();
        assert!(shown_to_the_user(&err), "{err}");
        assert!(err.contains("full"));
        assert_eq!(fs::metadata(&full).unwrap().len(), (MAX_BYTES + 1) as u64);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&full);
    }

    #[test]
    fn audit_verify_names_one_changed_row_a_deleted_row_and_a_truncated_tail() {
        let path = temp();
        append_at(&path, "island", "req-1", "allow", 1_000).unwrap();
        append_at(&path, "island", "req-2", "deny", 2_000).unwrap();
        append_at(&path, "phone", "req-3", "allow", 3_000).unwrap();
        let lines: Vec<String> = fs::read_to_string(&path).unwrap().lines().map(|s| s.to_string()).collect();
        assert_eq!(lines.len(), 3);

        let changed = format!("{}\n{}\n{}\n", lines[0], lines[1].replacen("deny", "allow", 1), lines[2]);
        fs::write(&path, &changed).unwrap();
        let err = verify_file(&path).unwrap_err();
        assert!(err.contains(&format!("{}", path.display())), "{err}");
        assert!(err.contains("line 2 was changed"), "{err}");
        assert!(err.contains("audit verify checks only this file"), "{err}");

        let deleted = format!("{}\n{}\n", lines[0], lines[2]);
        fs::write(&path, &deleted).unwrap();
        let err = verify_file(&path).unwrap_err();
        assert!(err.contains("line 2"), "{err}");
        assert!(err.contains("removed or moved"), "{err}");

        fs::write(&path, format!("{}\n", lines[0])).unwrap();
        let ok = verify_file(&path).unwrap();
        assert!(ok.contains("1 lines check out"), "{ok}");
        assert!(ok.contains("A truncated tail is not detected"), "{ok}");
        assert!(ok.contains(&format!("{}", path.display())), "{ok}");

        assert!(!wants_verify(&["--autostart".into()]));
        assert!(wants_verify(&["audit".into(), "verify".into()]));
        let _ = fs::remove_file(&path);
    }
}
