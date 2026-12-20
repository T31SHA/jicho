//! One approval at a time, accepted once.
//!
//! A local click or a remote decision can allow. Expiry and a missing decision
//! are `Deferred`, which means the agent's own prompt, never an automatic allow.
//! A remote decision is a P-256 signature over the canonical JSON of every field
//! except `sig`. `exec` and anything riskier need the device's biometric key.

use std::collections::{BTreeMap, HashMap};

use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1};
use serde_json::{json, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// How dangerous the tool call is. `exec` and above need a biometric key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Risk {
    Read,
    Write,
    Exec,
    Network,
    Destructive,
    Secret,
}

impl Risk {
    pub fn needs_biometric(self) -> bool {
        !matches!(self, Risk::Read | Risk::Write)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Once,
    Session,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalReq {
    pub id: String,
    pub nonce_hex: String,
    pub input_digest_hex: String,
    pub risk: Risk,
    pub created_at: i64,
    pub expires_at: i64,
    #[serde(default)]
    pub tainted: bool,
    #[serde(default)]
    pub taint_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    Allowed { scope: Scope },
    Denied,
    Deferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum RejectReason {
    #[error("unknown approval")]
    UnknownApproval,
    #[error("nonce does not match")]
    NonceMismatch,
    #[error("approval expired")]
    Expired,
    #[error("tool input changed")]
    DigestMismatch,
    #[error("already resolved")]
    AlreadyResolved,
    #[error("bad signature")]
    BadSignature,
    #[error("unknown device")]
    UnknownDevice,
    #[error("device revoked")]
    Revoked,
    #[error("this key cannot approve that risk")]
    WeakKeyForRisk,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    /// Uncompressed or raw SEC1 public key bytes, as `ring` verifies them.
    pub public_key: Vec<u8>,
    /// `true` for the per-use biometric key. `false` is the low-risk key.
    pub biometric: bool,
    pub revoked: bool,
}

#[derive(Clone, Debug)]
struct Pending {
    nonce_hex: String,
    input_digest_hex: String,
    risk: Risk,
    expires_at: i64,
    tainted: bool,
}

/// Decisions for the requests this process has seen. Not saved yet.
#[derive(Default)]
pub struct ApprovalEngine {
    pending: HashMap<String, Pending>,
    resolved: HashMap<String, Resolution>,
    devices: HashMap<String, Device>,
}

impl ApprovalEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_device(&mut self, device: Device) {
        self.devices.insert(device.id.clone(), device);
    }

    pub fn revoke(&mut self, id: &str) -> bool {
        match self.devices.get_mut(id) {
            Some(device) => {
                device.revoked = true;
                true
            }
            None => false,
        }
    }

    /// Withdraw a pending request after another agent answered or the request was cancelled.
    /// Later decisions for the same id are rejected as already resolved.
    pub fn withdraw(&mut self, id: &str) -> Option<Resolution> {
        if !self.pending.contains_key(id) {
            return None;
        }
        Some(self.finish(id, Resolution::Deferred))
    }

    /// SHA-256 of the canonical tool input. The phone signs this, not the raw text.
    pub fn digest(input: &[u8]) -> String {
        hex(&Sha256::digest(input))
    }

    /// Open a request. `nonce` is 16 bytes from the caller (the OS RNG in the app).
    /// The default lifetime is 600 seconds.
    pub fn request(&mut self, id: impl Into<String>, input: &[u8], risk: Risk, nonce: [u8; 16], now: i64) -> ApprovalReq {
        self.request_for(id, input, risk, nonce, now, 600)
    }

    pub fn request_for(&mut self, id: impl Into<String>, input: &[u8], risk: Risk, nonce: [u8; 16], now: i64, ttl: i64) -> ApprovalReq {
        self.request_for_tainted(id, input, risk, nonce, now, ttl, None)
    }

    /// Open a request with optional session taint context.
    pub fn request_for_tainted(&mut self, id: impl Into<String>, input: &[u8], risk: Risk, nonce: [u8; 16], now: i64, ttl: i64, taint_reason: Option<String>) -> ApprovalReq {
        let id = id.into();
        let nonce_hex = hex(&nonce);
        let input_digest_hex = Self::digest(input);
        let expires_at = now.saturating_add(ttl.max(1));
        self.pending.insert(
            id.clone(),
            Pending { nonce_hex: nonce_hex.clone(), input_digest_hex: input_digest_hex.clone(), risk, expires_at, tainted: taint_reason.is_some() },
        );
        let tainted = taint_reason.is_some();
        ApprovalReq { id, nonce_hex, input_digest_hex, risk, created_at: now, expires_at, tainted, taint_reason }
    }

    pub fn resolve_local(&mut self, id: &str, allow: bool, scope: Scope, now: i64) -> Result<Resolution, RejectReason> {
        if self.resolved.contains_key(id) {
            return Err(RejectReason::AlreadyResolved);
        }
        let Some(pending) = self.pending.get(id) else {
            return Err(RejectReason::UnknownApproval);
        };
        if now >= pending.expires_at {
            return Ok(self.finish(id, Resolution::Deferred));
        }
        let resolution = if allow { Resolution::Allowed { scope } } else { Resolution::Denied };
        Ok(self.finish(id, resolution))
    }

    /// Every pending request whose time is up becomes `Deferred`.
    pub fn expire_due(&mut self, now: i64) -> Vec<(String, Resolution)> {
        let due: Vec<String> = self.pending.iter().filter(|(_, p)| now >= p.expires_at).map(|(id, _)| id.clone()).collect();
        due.into_iter().map(|id| {
            let resolution = self.finish(&id, Resolution::Deferred);
            (id, resolution)
        }).collect()
    }

    pub fn resolve_remote(&mut self, decision: &RemoteDecision, now: i64) -> Result<Resolution, RejectReason> {
        if self.resolved.contains_key(&decision.approval_id) {
            return Err(RejectReason::AlreadyResolved);
        }
        let Some(pending) = self.pending.get(&decision.approval_id).cloned() else {
            return Err(RejectReason::UnknownApproval);
        };
        if now >= pending.expires_at {
            self.finish(&decision.approval_id, Resolution::Deferred);
            return Err(RejectReason::Expired);
        }
        if !constant_eq(decision.nonce_hex.as_bytes(), pending.nonce_hex.as_bytes()) {
            return Err(RejectReason::NonceMismatch);
        }
        if !constant_eq(decision.input_digest_hex.as_bytes(), pending.input_digest_hex.as_bytes()) {
            return Err(RejectReason::DigestMismatch);
        }
        let Some(device) = self.devices.get(&decision.device_id) else {
            return Err(RejectReason::UnknownDevice);
        };
        if device.revoked {
            return Err(RejectReason::Revoked);
        }
        if (pending.risk.needs_biometric() || pending.tainted) && !device.biometric {
            return Err(RejectReason::WeakKeyForRisk);
        }
        if !verify_signature(&device.public_key, &decision.canonical(), &decision.sig) {
            return Err(RejectReason::BadSignature);
        }
        let resolution = match decision.decision.as_str() {
            "allow" => Resolution::Allowed { scope: decision.scope },
            "deny" => Resolution::Denied,
            _ => return Err(RejectReason::BadSignature),
        };
        Ok(self.finish(&decision.approval_id, resolution))
    }

    fn finish(&mut self, id: &str, resolution: Resolution) -> Resolution {
        self.pending.remove(id);
        self.resolved.insert(id.to_string(), resolution.clone());
        resolution
    }
}

/// A decision the phone signed. `canonical` is what was signed: every field except `sig`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteDecision {
    pub approval_id: String,
    pub nonce_hex: String,
    pub decision: String,
    pub scope: Scope,
    pub device_id: String,
    pub input_digest_hex: String,
    pub sig: Vec<u8>,
}

impl RemoteDecision {
    pub fn canonical(&self) -> Vec<u8> {
        let mut map = BTreeMap::new();
        map.insert("approval_id".to_string(), json!(self.approval_id));
        map.insert("decision".to_string(), json!(self.decision));
        map.insert("device_id".to_string(), json!(self.device_id));
        map.insert("input_digest".to_string(), json!(self.input_digest_hex));
        map.insert("nonce".to_string(), json!(self.nonce_hex));
        map.insert("scope".to_string(), json!(match self.scope {
            Scope::Once => "once",
            Scope::Session => "session",
        }));
        serde_json::to_vec(&Value::Object(map.into_iter().collect())).expect("canonical json")
    }
}

fn verify_signature(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public_key).verify(message, signature).is_ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};

    fn make_device(biometric: bool) -> (Device, EcdsaKeyPair) {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, doc.as_ref(), &rng).unwrap();
        let device = Device { id: "phone-a".into(), public_key: pair.public_key().as_ref().to_vec(), biometric, revoked: false };
        (device, pair)
    }

    fn signed(pair: &EcdsaKeyPair, req: &ApprovalReq, decision: &str, scope: Scope) -> RemoteDecision {
        let mut remote = RemoteDecision {
            approval_id: req.id.clone(),
            nonce_hex: req.nonce_hex.clone(),
            decision: decision.into(),
            scope,
            device_id: "phone-a".into(),
            input_digest_hex: req.input_digest_hex.clone(),
            sig: Vec::new(),
        };
        let rng = SystemRandom::new();
        remote.sig = pair.sign(&rng, &remote.canonical()).unwrap().as_ref().to_vec();
        remote
    }

    #[test]
    fn a_click_allows_once_and_a_second_click_does_not() {
        let mut engine = ApprovalEngine::new();
        let req = engine.request("a", b"npm test", Risk::Exec, [1; 16], 1_000);
        assert_eq!(engine.resolve_local("a", true, Scope::Once, 1_010).unwrap(), Resolution::Allowed { scope: Scope::Once });
        assert_eq!(engine.resolve_local("a", true, Scope::Once, 1_011).unwrap_err(), RejectReason::AlreadyResolved);
        assert!(req.expires_at > req.created_at);
    }

    #[test]
    fn expiry_is_deferred_and_never_an_allow() {
        let mut engine = ApprovalEngine::new();
        engine.request_for("a", b"rm -rf /", Risk::Destructive, [2; 16], 1_000, 10);
        assert_eq!(engine.resolve_local("a", true, Scope::Once, 1_010).unwrap(), Resolution::Deferred);
        assert_eq!(engine.expire_due(2_000), Vec::<(String, Resolution)>::new());
        engine.request_for("b", b"ls", Risk::Read, [3; 16], 1_000, 10);
        let due = engine.expire_due(1_010);
        assert_eq!(due, vec![("b".into(), Resolution::Deferred)]);
        assert_eq!(engine.resolve_local("b", true, Scope::Once, 1_011).unwrap_err(), RejectReason::AlreadyResolved);
    }

    #[test]
    fn withdrawing_a_pending_request_defers_it_once() {
        let mut engine = ApprovalEngine::new();
        engine.request("a", b"command", Risk::Read, [7; 16], 1);
        assert_eq!(engine.withdraw("a"), Some(Resolution::Deferred));
        assert_eq!(engine.withdraw("a"), None);
        assert_eq!(engine.resolve_local("a", true, Scope::Once, 2).unwrap_err(), RejectReason::AlreadyResolved);
    }

    #[test]
    fn withdrawing_unknown_or_resolved_request_returns_none() {
        let mut engine = ApprovalEngine::new();
        assert_eq!(engine.withdraw("missing"), None);
        engine.request("a", b"command", Risk::Read, [8; 16], 1);
        engine.resolve_local("a", false, Scope::Once, 2).unwrap();
        assert_eq!(engine.withdraw("a"), None);
    }

    #[test]
    fn a_signed_decision_is_accepted_once_and_the_failures_are_named() {
        let (device, pair) = make_device(true);
        let mut engine = ApprovalEngine::new();
        engine.add_device(device);
        let req = engine.request("a", b"cargo test", Risk::Exec, [9; 16], 5_000);
        let good = signed(&pair, &req, "allow", Scope::Session);
        assert_eq!(engine.resolve_remote(&good, 5_100).unwrap(), Resolution::Allowed { scope: Scope::Session });
        assert_eq!(engine.resolve_remote(&good, 5_101).unwrap_err(), RejectReason::AlreadyResolved);

        let mut engine = ApprovalEngine::new();
        let (device, pair) = make_device(true);
        engine.add_device(device);
        let req = engine.request("a", b"cargo test", Risk::Exec, [9; 16], 5_000);
        let mut bad = signed(&pair, &req, "allow", Scope::Once);
        bad.sig[0] ^= 0xff;
        assert_eq!(engine.resolve_remote(&bad, 5_100).unwrap_err(), RejectReason::BadSignature);
        assert!(engine.pending.contains_key("a"), "a bad signature does not consume the request");

        bad.sig = signed(&pair, &req, "allow", Scope::Once).sig;
        bad.nonce_hex = "00".repeat(16);
        assert_eq!(engine.resolve_remote(&bad, 5_100).unwrap_err(), RejectReason::NonceMismatch);

        bad.nonce_hex = req.nonce_hex.clone();
        bad.input_digest_hex = "ab".repeat(32);
        assert_eq!(engine.resolve_remote(&bad, 5_100).unwrap_err(), RejectReason::DigestMismatch);

        assert_eq!(engine.resolve_remote(&signed(&pair, &req, "deny", Scope::Once), 5_700).unwrap_err(), RejectReason::Expired);
        assert_eq!(engine.resolve_local("a", true, Scope::Once, 5_701).unwrap_err(), RejectReason::AlreadyResolved);
    }

    #[test]
    fn a_revoked_device_and_a_low_risk_key_cannot_allow_exec() {
        let (mut device, pair) = make_device(false);
        let mut engine = ApprovalEngine::new();
        engine.add_device(device.clone());
        let req = engine.request("a", b"bash", Risk::Exec, [4; 16], 100);
        let decision = signed(&pair, &req, "allow", Scope::Once);
        assert_eq!(engine.resolve_remote(&decision, 110).unwrap_err(), RejectReason::WeakKeyForRisk);

        device.biometric = true;
        engine.devices.get_mut("phone-a").unwrap().biometric = true;
        engine.revoke("phone-a");
        assert_eq!(engine.resolve_remote(&decision, 110).unwrap_err(), RejectReason::Revoked);
        assert_eq!(engine.resolve_remote(&decision, 110).unwrap_err(), RejectReason::Revoked);
        let _ = device;
    }

    #[test]
    fn a_low_key_cannot_allow_a_tainted_request_even_at_read_risk() {
        let (device, pair) = make_device(false);
        let mut engine = ApprovalEngine::new();
        engine.add_device(device);
        let req = engine.request_for_tainted("tainted", b"read", Risk::Read, [6; 16], 100, 600, Some("WebFetch: remote text".into()));
        assert!(req.tainted);
        assert_eq!(req.taint_reason.as_deref(), Some("WebFetch: remote text"));
        let decision = signed(&pair, &req, "allow", Scope::Once);
        assert_eq!(engine.resolve_remote(&decision, 101).unwrap_err(), RejectReason::WeakKeyForRisk);
    }

    #[test]
    fn no_allow_without_a_real_decision() {
        let mut engine = ApprovalEngine::new();
        let (device, pair) = make_device(true);
        engine.add_device(device);
        let mut state = 0x1234_5678u64;
        for n in 0..10_000 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let id = format!("id-{n}");
            let nonce = (state as u128).to_le_bytes();
            let mut nonce_arr = [0u8; 16];
            nonce_arr.copy_from_slice(&nonce);
            let req = engine.request(&id, format!("cmd-{state}").as_bytes(), Risk::Exec, nonce_arr, n as i64);
            let junk = RemoteDecision {
                approval_id: id.clone(),
                nonce_hex: if state % 5 == 0 { "ff".repeat(16) } else { req.nonce_hex.clone() },
                decision: "allow".into(),
                scope: Scope::Once,
                device_id: if state % 7 == 0 { "nope".into() } else { "phone-a".into() },
                input_digest_hex: req.input_digest_hex.clone(),
                sig: vec![state as u8; 8],
            };
            let err = engine.resolve_remote(&junk, n as i64).unwrap_err();
            assert_ne!(err, RejectReason::AlreadyResolved);
            assert!(!matches!(engine.resolve_local(&id, false, Scope::Once, n as i64).unwrap(), Resolution::Allowed { .. }));
            // A real signature still works, and only once.
            if n % 50 == 0 {
                let req = engine.request(format!("ok-{n}"), b"echo hi", Risk::Read, [n as u8; 16], n as i64);
                // The read-risk request can be signed by the biometric key too.
                let decision = signed(&pair, &req, "allow", Scope::Once);
                assert!(matches!(engine.resolve_remote(&decision, n as i64).unwrap(), Resolution::Allowed { .. }));
                assert_eq!(engine.resolve_remote(&decision, n as i64).unwrap_err(), RejectReason::AlreadyResolved);
            }
        }
    }
}
