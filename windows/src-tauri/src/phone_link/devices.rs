// One pairing code per phone, and the P-256 public key that phone may send with hello.
//
// The shared code still works. A phone that has its own code keeps it when the user presses
// Pair again. Revoke closes the connection that used that code and rejects it afterwards.
// The private key stays on the phone. This list only stores the public key, and the code,
// in the OS keystore.

use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use super::hub::constant_eq;
use super::pairing::{self, SecretStore};

pub const STORE_KEY: &str = "phone-link-devices";

const MAX_LIVE: usize = 8;
const MAX_STORED: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    last_seen: u64,
    #[serde(default)]
    public_key: String,
    #[serde(default)]
    p_low_pub: String,
    token: String,
    #[serde(default)]
    revoked: bool,
    #[serde(default)]
    v2_secret_present: bool,
    #[serde(skip)]
    v2_secret: Option<Vec<u8>>,
}

#[derive(Clone, Default)]
pub struct Registry {
    devices: Vec<Device>,
    /// The keystore held something that was not this list. Refuse to overwrite it.
    broken: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    devices: Vec<Device>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub has_key: bool,
    pub platform: String,
    pub last_seen: u64,
    pub secure: bool,
}

impl Registry {
    pub fn push_targets(&self) -> Vec<PushTarget> {
        self.devices.iter().filter(|d| !d.revoked).filter_map(|d| {
            d.v2_secret.as_ref().filter(|_| d.v2_secret_present).map(|secret| PushTarget { device_id: d.id.clone(), device_secret: secret.clone(), pairing_token: d.token.clone() })
        }).collect()
    }

    /// Installs a v2 device secret in memory. Call `set_v2_secret_keystore` to persist it.
    pub fn set_v2_secret(&mut self, id: &str, secret: Vec<u8>) -> Result<(), String> {
        if secret.len() != 32 { return Err("device secret must be 32 bytes".into()); }
        let device = self.devices.iter_mut().find(|d| d.id == id && !d.revoked).ok_or("unknown phone")?;
        device.v2_secret_present = true;
        device.v2_secret = Some(secret);
        Ok(())
    }

    pub fn set_v2_secret_keystore(&mut self, id: &str, secret: Vec<u8>, store: &dyn SecretStore) -> Result<(), String> {
        if secret.len() != 32 { return Err("device secret must be 32 bytes".into()); }
        store.set(&format!("phone-link-device-v2-{id}"), &b64_encode(&secret))?;
        self.set_v2_secret(id, secret)
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    pub fn load(store: &dyn SecretStore) -> Registry {
        let Some(raw) = store.get(STORE_KEY) else {
            return Registry::default();
        };
        match serde_json::from_str::<Stored>(&raw) {
            Ok(stored) => Registry { devices: sanitize(stored.devices).into_iter().map(|mut d| {
                if d.v2_secret_present {
                    d.v2_secret = store.get(&format!("phone-link-device-v2-{}", d.id)).and_then(|v| b64_decode(&v));
                    if d.v2_secret.as_ref().is_none_or(|secret| secret.len() != 32) { d.v2_secret_present = false; d.v2_secret = None; }
                }
                d
            }).collect(), broken: false },
            Err(_) => Registry { devices: Vec::new(), broken: true },
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&Stored { devices: self.devices.clone() }).unwrap_or_else(|_| "{\"devices\":[]}".into())
    }

    /// How a decision from this connection may be applied.
    ///
    /// A phone that has enrolled a key must sign, including when it reconnects with the shared code.
    /// The shared code cannot be tied to one key-less phone once any key exists. A list that cannot
    /// be read is a refusal, not a return to the fingerprint.
    pub fn decision_gate(&self, connection_token: &str) -> DecisionGate {
        if self.broken {
            return DecisionGate::Deny;
        }
        let mut matched: Option<&Device> = None;
        for device in &self.devices {
            if constant_eq(device.token.as_bytes(), connection_token.as_bytes()) {
                matched = Some(device);
            }
        }
        if let Some(device) = matched {
            if device.revoked {
                return DecisionGate::Deny;
            }
            if device.public_key.is_empty() {
                return DecisionGate::Fingerprint;
            }
            return DecisionGate::Signature { only: Some(device.id.clone()) };
        }
        if self.devices.iter().any(|device| !device.public_key.is_empty()) {
            return DecisionGate::Signature { only: None };
        }
        DecisionGate::Fingerprint
    }

    /// The enrolled key named by a signed decision. A revoked key and a missing list are not a signer.
    pub fn signer_for_id(&self, id: &str) -> Option<Signer> {
        if self.broken || id.is_empty() {
            return None;
        }
        let device = self.devices.iter().find(|device| device.id == id && !device.revoked && !device.public_key.is_empty())?;
        let public_key = b64_decode(&device.public_key)?;
        Some(Signer { id: device.id.clone(), public_key })
    }

    /// What to do with one decision message. A required signature that is missing is a refusal.
    pub fn classify_phone_decision(&self, connection_token: &str, device_id: &str, has_signature: bool) -> ClassifiedDecision {
        match self.decision_gate(connection_token) {
            DecisionGate::Deny => ClassifiedDecision::Reject,
            DecisionGate::Fingerprint => ClassifiedDecision::Fingerprint,
            DecisionGate::Signature { only } => {
                if !has_signature {
                    return ClassifiedDecision::Reject;
                }
                if let Some(id) = only.as_deref() {
                    if id != device_id {
                        return ClassifiedDecision::Reject;
                    }
                }
                match self.signer_for_id(device_id) {
                    Some(signer) => ClassifiedDecision::Signed(signer),
                    None => ClassifiedDecision::Reject,
                }
            }
        }
    }

    /// True when this code belongs to a phone that has not been revoked.
    /// Every stored code is compared, so a miss does not stop early.
    pub fn accepts(&self, token: &str) -> bool {
        if self.broken || !pairing::is_token(token) {
            return false;
        }
        let mut ok = false;
        for device in &self.devices {
            let same = constant_eq(device.token.as_bytes(), token.as_bytes());
            if same && !device.revoked {
                ok = true;
            }
        }
        ok
    }

    /// A new code, with no key yet. The phone can attach its key on hello.
    pub fn issue(&mut self, name: &str) -> Result<Issued, String> {
        self.room()?;
        let device = Device {
            id: random_id()?,
            name: clean_name(name),
            platform: String::new(),
            last_seen: 0,
            public_key: String::new(),
            p_low_pub: String::new(),
            token: random_token()?,
            revoked: false,
            v2_secret_present: false,
            v2_secret: None,
        };
        let issued = Issued { id: device.id.clone(), token: device.token.clone() };
        self.devices.push(device);
        Ok(issued)
    }

    /// The shared code was accepted and the phone sent a P-256 public key.
    /// The same key returns the same code. A revoked key is refused.
    pub fn enroll(&mut self, name: &str, public_key: &str) -> Result<Issued, String> {
        let key = normalize_key(public_key).ok_or("bad public key")?;
        if let Some(device) = self.devices.iter().find(|d| d.public_key == key) {
            if device.revoked {
                return Err("revoked".into());
            }
            return Ok(Issued { id: device.id.clone(), token: device.token.clone() });
        }
        self.room()?;
        let device = Device {
            id: random_id()?,
            name: clean_name(name),
            platform: String::new(),
            last_seen: 0,
            public_key: key,
            p_low_pub: String::new(),
            token: random_token()?,
            revoked: false,
            v2_secret_present: false,
            v2_secret: None,
        };
        let issued = Issued { id: device.id.clone(), token: device.token.clone() };
        self.devices.push(device);
        Ok(issued)
    }

    /// The phone authenticated with its own code and sent a public key. Bind it if this code has none.
    pub fn attach_key(&mut self, token: &str, public_key: &str) -> Result<Issued, String> {
        let key = normalize_key(public_key).ok_or("bad public key")?;
        if self.devices.iter().any(|d| d.public_key == key && !constant_eq(d.token.as_bytes(), token.as_bytes())) {
            return Err("key already used".into());
        }
        let device = self
            .devices
            .iter_mut()
            .find(|d| !d.revoked && constant_eq(d.token.as_bytes(), token.as_bytes()))
            .ok_or("unknown phone")?;
        if device.public_key.is_empty() {
            device.public_key = key;
        } else if device.public_key != key {
            return Err("different key".into());
        }
        Ok(Issued { id: device.id.clone(), token: device.token.clone() })
    }

    /// Revoke one phone. The returned code is what a live connection authenticated with.
    pub fn revoke(&mut self, id: &str) -> Option<String> {
        let device = self.devices.iter_mut().find(|d| d.id == id && !d.revoked)?;
        device.revoked = true;
        let token = device.token.clone();
        self.trim();
        Some(token)
    }

    pub fn revoke_token(&mut self, token: &str) -> bool {
        let Some(id) = self.devices.iter().find(|d| !d.revoked && constant_eq(d.token.as_bytes(), token.as_bytes())).map(|d| d.id.clone()) else { return false };
        self.revoke(&id).is_some()
    }

    pub fn revoke_keystore(&mut self, id: &str, store: &dyn SecretStore) -> Result<Option<String>, String> {
        if !self.devices.iter().any(|d| d.id == id && !d.revoked) { return Ok(None); }
        store.delete(&format!("phone-link-device-v2-{id}"))?;
        let token = self.revoke(id).expect("active device checked before keystore deletion");
        if let Some(device) = self.devices.iter_mut().find(|d| d.id == id) {
            device.v2_secret = None;
            device.v2_secret_present = false;
        }
        Ok(Some(token))
    }

    pub fn hello(&mut self, token: &str, name: &str, platform: &str, now_ms: u64) {
        if let Some(device) = self.devices.iter_mut().find(|d| !d.revoked && constant_eq(d.token.as_bytes(), token.as_bytes())) {
            if !name.trim().is_empty() { device.name = clean_name(name); }
            if matches!(platform, "android" | "ios") { device.platform = platform.to_string(); }
            device.last_seen = now_ms;
        }
    }

    pub fn views(&self) -> Result<Vec<DeviceView>, String> {
        if self.broken {
            return Err("the saved phone list could not be read".into());
        }
        Ok(self
            .devices
            .iter()
            .filter(|d| !d.revoked)
            .map(|d| DeviceView { id: d.id.clone(), name: d.name.clone(), has_key: !d.public_key.is_empty(), platform: d.platform.clone(), last_seen: d.last_seen, secure: !d.p_low_pub.is_empty() })
            .collect())
    }

    pub fn enroll_v2(&mut self, paired: &jicho_core::pairing_v2::PairedDevice, token: &str) -> Result<(), String> {
        let device = self.devices.iter_mut().find(|d| !d.revoked && constant_eq(d.token.as_bytes(), token.as_bytes())).ok_or("unknown phone")?;
        device.id = paired.id.clone();
        device.name = clean_name(&paired.name);
        device.platform = paired.platform.clone();
        device.public_key = b64_encode(&paired.p_pub);
        device.p_low_pub = b64_encode(&paired.p_low_pub);
        device.last_seen = (paired.created_at as u64).saturating_mul(1000);
        Ok(())
    }

    pub fn v2_public_key(&self, id: &str, high: bool) -> Option<Vec<u8>> {
        let d = self.devices.iter().find(|d| d.id == id && !d.revoked)?;
        b64_decode(if high { &d.public_key } else { &d.p_low_pub })
    }

    pub fn has_v2_keys(&self, id: &str) -> bool {
        self.devices.iter().any(|d| d.id == id && !d.revoked && !d.p_low_pub.is_empty())
    }

    fn room(&mut self) -> Result<(), String> {
        if self.broken {
            return Err("the saved phone list could not be read".into());
        }
        if self.devices.iter().filter(|d| !d.revoked).count() >= MAX_LIVE {
            return Err("too many phones".into());
        }
        self.trim();
        Ok(())
    }

    fn trim(&mut self) {
        while self.devices.len() > MAX_STORED {
            let Some(index) = self.devices.iter().position(|d| d.revoked) else {
                break;
            };
            self.devices.remove(index);
        }
    }
}

pub struct Issued {
    pub id: String,
    pub token: String,
}

#[derive(Clone)]
pub struct PushTarget {
    pub device_id: String,
    pub device_secret: Vec<u8>,
    pub pairing_token: String,
}

pub struct Signer {
    pub id: String,
    pub public_key: Vec<u8>,
}

/// Whether this connection may use the old fingerprint, must present a signature, or is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionGate {
    Fingerprint,
    /// `only` is set when the connection's code belongs to one device: the signature must name that device.
    Signature { only: Option<String> },
    Deny,
}

/// The result of reading one decision against the device list.
pub enum ClassifiedDecision {
    Fingerprint,
    Signed(Signer),
    Reject,
}

fn sanitize(devices: Vec<Device>) -> Vec<Device> {
    devices
        .into_iter()
        .filter_map(|mut device| {
            if !pairing::is_token(&device.token) {
                return None;
            }
            if !device.public_key.is_empty() {
                device.public_key = normalize_key(&device.public_key)?;
            }
            if !device.p_low_pub.is_empty() {
                device.p_low_pub = normalize_key(&device.p_low_pub)?;
            }
            Some(device)
        })
        .collect()
}

fn clean_name(name: &str) -> String {
    let trimmed = name.trim();
    let source = if trimmed.is_empty() { "Phone" } else { trimmed };
    source.chars().filter(|c| !c.is_control()).take(48).collect()
}

fn random_id() -> Result<String, String> {
    let mut bytes = [0u8; 8];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "no secure random source".to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn random_token() -> Result<String, String> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "no secure random source".to_string())?;
    Ok(bytes.iter().map(|b| ALPHABET[(b & 63) as usize] as char).collect())
}

/// Canonical base64url of a P-256 uncompressed point, or nothing if it is not one.
pub fn normalize_key(text: &str) -> Option<String> {
    let point = b64_decode(text.trim())?;
    if point.len() != 65 || point[0] != 0x04 {
        return None;
    }
    let mine = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).ok()?;
    let peer = UnparsedPublicKey::new(&ECDH_P256, &point);
    // Agreeing throws the shared secret away. It is only a check that the point is on the curve.
    agree_ephemeral(mine, &peer, |_| ()).ok()?;
    Some(b64_encode(&point))
}

fn b64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    if i < bytes.len() {
        let mut n = (bytes[i] as u32) << 16;
        if bytes.len() - i == 2 {
            n |= (bytes[i + 1] as u32) << 8;
        }
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if bytes.len() - i == 2 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
    }
    out
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace() && *c != '=').map(|c| match c {
        '+' => '-',
        '/' => '_',
        other => other,
    }).collect();
    let bytes = cleaned.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let n = ((b64_val(bytes[i])? as u32) << 18)
            | ((b64_val(bytes[i + 1])? as u32) << 12)
            | ((b64_val(bytes[i + 2])? as u32) << 6)
            | b64_val(bytes[i + 3])? as u32;
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
        i += 4;
    }
    match bytes.len() - i {
        0 => {}
        2 => {
            let hi = b64_val(bytes[i])?;
            let lo = b64_val(bytes[i + 1])?;
            if lo & 0x0f != 0 {
                return None;
            }
            out.push((hi << 2) | (lo >> 4));
        }
        3 => {
            let a = b64_val(bytes[i])?;
            let b = b64_val(bytes[i + 1])?;
            let c = b64_val(bytes[i + 2])?;
            if c & 0x03 != 0 {
                return None;
            }
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        }
        _ => return None,
    }
    Some(out)
}

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
pub fn sample_p256_point() -> String {
    use ring::signature::{self, KeyPair};
    let rng = SystemRandom::new();
    let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
    let pair = signature::EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    normalize_key(&b64_encode(pair.public_key().as_ref())).expect("ring produced a P-256 point")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_link::pairing::tests::MemStore;

    #[test]
    fn a_device_code_works_until_revoke_and_survives_a_reload() {
        let mut registry = Registry::default();
        let issued = registry.issue("Pixel").unwrap();
        assert!(registry.accepts(&issued.token));
        let store = MemStore::default();
        store.set(STORE_KEY, &registry.to_json()).unwrap();
        let loaded = Registry::load(&store);
        assert!(loaded.accepts(&issued.token));
        assert!(!loaded.accepts("short"));
        let mut loaded = loaded;
        let token = loaded.revoke(&issued.id).unwrap();
        assert_eq!(token, issued.token);
        assert!(!loaded.accepts(&issued.token));
        assert!(loaded.views().unwrap().is_empty());
    }

    #[test]
    fn push_targets_require_a_live_device_with_a_keystore_secret() {
        let mut registry = Registry::default();
        let v1 = registry.issue("legacy").unwrap();
        let v2 = registry.issue("v2").unwrap();
        registry.set_v2_secret(&v2.id, vec![9; 32]).unwrap();
        assert_eq!(registry.push_targets().iter().map(|t| t.device_id.as_str()).collect::<Vec<_>>(), [v2.id.as_str()]);
        registry.revoke(&v2.id).unwrap();
        assert!(registry.push_targets().is_empty());
        assert!(registry.set_v2_secret(&v1.id, vec![1; 31]).is_err());
    }

    #[test]
    fn revoke_keystore_removes_the_per_device_secret() {
        let store = MemStore::default();
        let mut registry = Registry::default();
        let issued = registry.issue("v2").unwrap();
        registry.set_v2_secret_keystore(&issued.id, vec![6; 32], &store).unwrap();
        assert!(store.get(&format!("phone-link-device-v2-{}", issued.id)).is_some());
        assert_eq!(registry.revoke_keystore(&issued.id, &store).unwrap(), Some(issued.token));
        assert_eq!(store.get(&format!("phone-link-device-v2-{}", issued.id)).as_deref(), Some(""));
        assert!(registry.push_targets().is_empty());
    }

    #[test]
    fn admitted_device_hello_updates_platform_and_last_seen() {
        let mut registry = Registry::default();
        let issued = registry.issue("Pixel").unwrap();
        registry.hello(&issued.token, "Pixel 9", "android", 1_735_000_123_456);
        let view = &registry.views().unwrap()[0];
        assert_eq!(view.name, "Pixel 9");
        assert_eq!(view.platform, "android");
        assert_eq!(view.last_seen, 1_735_000_123_456);
        let loaded = serde_json::from_str::<Stored>("{\"devices\":[{\"id\":\"d\",\"name\":\"Phone\",\"token\":\"legacy-token-0123456789abcd\"}]}").unwrap();
        assert_eq!(loaded.devices[0].platform, "");
        assert_eq!(loaded.devices[0].last_seen, 0);
    }

    #[test]
    fn the_same_key_enrolls_once_and_a_revoked_key_cannot_come_back() {
        let point = sample_p256_point();
        let mut registry = Registry::default();
        let first = registry.enroll("Pixel", &point).unwrap();
        let again = registry.enroll("Pixel", &point).unwrap();
        assert_eq!(first.token, again.token);
        assert_eq!(registry.views().unwrap().len(), 1);
        assert!(registry.views().unwrap()[0].has_key);
        registry.revoke(&first.id).unwrap();
        assert!(registry.enroll("Pixel", &point).is_err());
        assert!(normalize_key("not-a-key").is_none());
    }

    #[test]
    fn a_code_can_take_its_key_and_a_second_phone_cannot_reuse_it() {
        let point = sample_p256_point();
        let mut registry = Registry::default();
        let issued = registry.issue("Phone").unwrap();
        let bound = registry.attach_key(&issued.token, &point).unwrap();
        assert_eq!(bound.token, issued.token);
        let other = registry.issue("Other").unwrap();
        assert!(registry.attach_key(&other.token, &point).is_err());
    }

    #[test]
    fn eight_live_phones_is_the_limit_and_a_broken_list_is_not_overwritten() {
        let mut registry = Registry::default();
        for _ in 0..8 {
            registry.issue("Phone").unwrap();
        }
        assert!(registry.issue("Phone").is_err());
        let broken = Registry { devices: Vec::new(), broken: true };
        assert!(!broken.accepts("anything-0123456789abcdef"));
        let store = MemStore::default();
        store.set(STORE_KEY, "nope").unwrap();
        let loaded = Registry::load(&store);
        assert!(loaded.is_broken());
        assert!(loaded.views().is_err());
    }

    #[test]
    fn the_shared_code_cannot_approve_without_a_signature_once_a_key_exists() {
        let mut registry = Registry::default();
        let shared = "shared-token-0123456789abcd";
        assert_eq!(registry.decision_gate(shared), DecisionGate::Fingerprint);
        let enrolled = registry.enroll("Pixel", &sample_p256_point()).unwrap();
        assert_eq!(registry.decision_gate(shared), DecisionGate::Signature { only: None });
        assert!(matches!(
            registry.classify_phone_decision(shared, "", false),
            ClassifiedDecision::Reject
        ));
        assert!(matches!(
            registry.classify_phone_decision(shared, &enrolled.id, true),
            ClassifiedDecision::Signed(_)
        ));
        match registry.decision_gate(&enrolled.token) {
            DecisionGate::Signature { only: Some(id) } => assert_eq!(id, enrolled.id),
            other => panic!("the phone's own code must name that phone, got {other:?}"),
        }
        // A signature that names some other id is not this phone's key.
        assert!(matches!(
            registry.classify_phone_decision(&enrolled.token, "someone-else", true),
            ClassifiedDecision::Reject
        ));
    }

    #[test]
    fn revoking_one_device_does_not_change_another_devices_decision_gate() {
        let mut registry = Registry::default();
        let a = registry.enroll("Phone A", &sample_p256_point()).unwrap();
        let b = registry.enroll("Phone B", &sample_p256_point()).unwrap();
        assert!(matches!(registry.classify_phone_decision(&a.token, &a.id, true), ClassifiedDecision::Signed(_)));
        assert!(matches!(registry.classify_phone_decision(&b.token, &b.id, true), ClassifiedDecision::Signed(_)));
        registry.revoke(&a.id).unwrap();
        assert!(matches!(registry.classify_phone_decision(&a.token, &a.id, true), ClassifiedDecision::Reject));
        assert!(matches!(registry.classify_phone_decision(&b.token, &b.id, true), ClassifiedDecision::Signed(_)));
    }

    #[test]
    fn a_device_list_that_cannot_be_read_does_not_fall_back_to_the_fingerprint() {
        let broken = Registry { devices: Vec::new(), broken: true };
        assert_eq!(broken.decision_gate("shared-token-0123456789abcd"), DecisionGate::Deny);
        assert!(matches!(
            broken.classify_phone_decision("shared-token-0123456789abcd", "", false),
            ClassifiedDecision::Reject
        ));
        let mut live = Registry::default();
        let issued = live.issue("Phone").unwrap();
        assert_eq!(live.decision_gate(&issued.token), DecisionGate::Fingerprint);
    }
}
