//! JSON builders and strict parsers for pairing v2 approval frames.
use crate::approvals::{RemoteDecision, Scope};
use serde_json::{json, Value};

pub fn approval_v2(
    approval_id: &str,
    fingerprint: &str,
    nonce: &str,
    agent: &str,
    session: Value,
    tool: Value,
    risk: &str,
    scopes: Vec<String>,
    created_at: i64,
    expires_at: i64,
    host: &str,
) -> Value {
    json!({"type":"approval.v2","approval_id":approval_id,"fingerprint":fingerprint,"nonce":nonce,"agent":agent,"session":session,"tool":tool,"risk":risk,"scopes":scopes,"created_at":created_at,"expires_at":expires_at,"host":host})
}
pub fn approval_withdrawn(approval_id: &str, fingerprint: &str, reason: &str) -> Value {
    json!({"type":"approval.withdrawn","approval_id":approval_id,"fingerprint":fingerprint,"reason":reason})
}
pub fn parse_approval_v2(v: &Value) -> Result<Value, FrameError> {
    let o = v.as_object().ok_or(FrameError)?;
    let keys = [
        "type",
        "approval_id",
        "fingerprint",
        "nonce",
        "agent",
        "session",
        "tool",
        "risk",
        "scopes",
        "created_at",
        "expires_at",
        "host",
    ];
    if o.len() != keys.len() || o.keys().any(|k| !keys.contains(&k.as_str())) || strf(v, "type")? != "approval.v2" {
        return Err(FrameError);
    }
    for k in ["approval_id", "fingerprint", "nonce", "agent", "risk", "host"] {
        strf(v, k)?;
    }
    if !["read", "write", "exec", "network", "destructive", "secret"].contains(&strf(v, "risk")?)
        || !v["session"].is_object()
        || !v["tool"].is_object()
        || !v["scopes"].is_array()
        || !v["scopes"].as_array().unwrap().iter().all(Value::is_string)
        || !v["created_at"].is_i64()
        || !v["expires_at"].is_i64()
    {
        return Err(FrameError);
    }
    Ok(v.clone())
}
pub fn parse_approval_withdrawn(v: &Value) -> Result<Value, FrameError> {
    let o = v.as_object().ok_or(FrameError)?;
    let keys = ["type", "approval_id", "fingerprint", "reason"];
    if o.len() != keys.len()
        || o.keys().any(|k| !keys.contains(&k.as_str()))
        || strf(v, "type")? != "approval.withdrawn"
        || !["resolved", "expired", "withdrawn"].contains(&strf(v, "reason")?)
    {
        return Err(FrameError);
    }
    strf(v, "approval_id")?;
    strf(v, "fingerprint")?;
    Ok(v.clone())
}
pub fn decision_v2(d: &RemoteDecision) -> Value {
    json!({"type":"decision.v2","approval_id":d.approval_id,"nonce":d.nonce_hex,"decision":d.decision,"scope":match d.scope{Scope::Once=>"once",Scope::Session=>"session"},"device_id":d.device_id,"input_digest":d.input_digest_hex,"sig":enc(&d.sig)})
}
pub fn parse_decision_v2(v: &Value) -> Result<RemoteDecision, FrameError> {
    let o = v.as_object().ok_or(FrameError)?;
    let expected = [
        "type",
        "approval_id",
        "nonce",
        "decision",
        "scope",
        "device_id",
        "input_digest",
        "sig",
    ];
    if o.len() != expected.len() || o.keys().any(|k| !expected.contains(&k.as_str())) || strf(v, "type")? != "decision.v2" {
        return Err(FrameError);
    }
    let decision = strf(v, "decision")?.to_owned();
    if !["allow", "deny"].contains(&decision.as_str()) {
        return Err(FrameError);
    }
    let scope = match strf(v, "scope")? {
        "once" => Scope::Once,
        "session" => Scope::Session,
        _ => return Err(FrameError),
    };
    let sig = dec(strf(v, "sig")?)?;
    Ok(RemoteDecision {
        approval_id: strf(v, "approval_id")?.into(),
        nonce_hex: strf(v, "nonce")?.into(),
        decision,
        scope,
        device_id: strf(v, "device_id")?.into(),
        input_digest_hex: strf(v, "input_digest")?.into(),
        sig,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameError;
fn strf<'a>(v: &'a Value, k: &str) -> Result<&'a str, FrameError> {
    v.get(k).and_then(Value::as_str).ok_or(FrameError)
}
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
fn enc(b: &[u8]) -> String {
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as u32) << 16) | ((*c.get(1).unwrap_or(&0) as u32) << 8) | (*c.get(2).unwrap_or(&0) as u32);
        s.push(B64[(n >> 18) as usize & 63] as char);
        s.push(B64[(n >> 12) as usize & 63] as char);
        if c.len() > 1 {
            s.push(B64[(n >> 6) as usize & 63] as char)
        }
        if c.len() > 2 {
            s.push(B64[n as usize & 63] as char)
        }
    }
    s
}
fn dec(s: &str) -> Result<Vec<u8>, FrameError> {
    if s.contains('=') || s.len() % 4 == 1 {
        return Err(FrameError);
    }
    let mut out = Vec::new();
    let (mut a, mut bits) = (0u32, 0);
    for b in s.bytes() {
        a = (a << 6) | B64.iter().position(|x| *x == b).ok_or(FrameError)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((a >> bits) as u8)
        }
    }
    if bits > 0 && a & ((1 << bits) - 1) != 0 {
        return Err(FrameError);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decision_round_trip() {
        let d = RemoteDecision {
            approval_id: "a".into(),
            nonce_hex: "00".repeat(16),
            decision: "allow".into(),
            scope: Scope::Once,
            device_id: "d".into(),
            input_digest_hex: "11".repeat(32),
            sig: vec![1, 2, 3],
        };
        assert_eq!(parse_decision_v2(&decision_v2(&d)).unwrap(), d);
        let mut v = decision_v2(&d);
        v["extra"] = json!(1);
        assert!(parse_decision_v2(&v).is_err());
    }
}
#[cfg(test)]
mod vector_tests {
    use super::*;
    use crate::approvals::{ApprovalEngine, Resolution, Risk};
    use ring::{
        rand::SystemRandom,
        signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING},
    };
    #[test]
    fn shared_vectors_load_and_parse() {
        let v: Value = serde_json::from_str(include_str!("../tests/vectors/frames_v2.json")).unwrap();
        parse_approval_v2(&v["approval.v2"]).unwrap();
        parse_approval_withdrawn(&v["approval.withdrawn"]).unwrap();
        assert_eq!(parse_decision_v2(&v["decision.v2"]).unwrap().sig, vec![1, 2, 3]);
        let s = &v["sas"];
        let decode = |x: &str| {
            (0..x.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&x[i..i + 2], 16).unwrap())
                .collect::<Vec<_>>()
        };
        let otp: [u8; 16] = decode(s["otp"].as_str().unwrap()).try_into().unwrap();
        assert_eq!(
            crate::pairing_v2::sas(&otp, &decode(s["d_pub"].as_str().unwrap()), &decode(s["p_pub"].as_str().unwrap())),
            s["sas"].as_str().unwrap()
        );
    }
    #[test]
    fn signed_frame_resolves_and_revoked_device_is_rejected() {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, doc.as_ref(), &rng).unwrap();
        let mut engine = ApprovalEngine::new();
        engine.add_device(crate::approvals::Device {
            id: "A".into(),
            public_key: key.public_key().as_ref().to_vec(),
            biometric: true,
            revoked: false,
        });
        engine.add_device(crate::approvals::Device {
            id: "B".into(),
            public_key: key.public_key().as_ref().to_vec(),
            biometric: true,
            revoked: false,
        });
        let req = engine.request("one", b"cmd", Risk::Exec, [1; 16], 1);
        let mut d = RemoteDecision {
            approval_id: req.id.clone(),
            nonce_hex: req.nonce_hex.clone(),
            decision: "allow".into(),
            scope: Scope::Once,
            device_id: "B".into(),
            input_digest_hex: req.input_digest_hex.clone(),
            sig: vec![],
        };
        d.sig = key.sign(&rng, &d.canonical()).unwrap().as_ref().to_vec();
        assert_eq!(
            engine.resolve_remote(&parse_decision_v2(&decision_v2(&d)).unwrap(), 2).unwrap(),
            Resolution::Allowed { scope: Scope::Once }
        );
        let req = engine.request("two", b"cmd", Risk::Exec, [2; 16], 3);
        let mut d = RemoteDecision {
            approval_id: req.id.clone(),
            nonce_hex: req.nonce_hex.clone(),
            decision: "allow".into(),
            scope: Scope::Once,
            device_id: "A".into(),
            input_digest_hex: req.input_digest_hex.clone(),
            sig: vec![],
        };
        d.sig = key.sign(&rng, &d.canonical()).unwrap().as_ref().to_vec();
        engine.revoke("A");
        assert_eq!(engine.resolve_remote(&d, 4).unwrap_err(), crate::approvals::RejectReason::Revoked);
    }
}
