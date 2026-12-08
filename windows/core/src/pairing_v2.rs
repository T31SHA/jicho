//! Pairing v2 QR, short authentication string, and in-memory pairing state.
use crate::approvals::Device;
use ring::{
    aead, agreement, hkdf, hmac,
    rand::{SecureRandom, SystemRandom},
};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub struct PairingOffer {
    pub desktop_pub: Vec<u8>,
    pub e_d_pub: Vec<u8>,
    e_d: Option<agreement::EphemeralPrivateKey>,
    pub otp: [u8; 16],
    pub exp: i64,
    pub relay: Option<(String, String)>,
}
impl std::fmt::Debug for PairingOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingOffer").field("desktop_pub", &self.desktop_pub).field("e_d_pub", &self.e_d_pub)
            .field("otp", &"<redacted>").field("exp", &self.exp).field("relay", &self.relay).finish()
    }
}
impl Drop for PairingOffer {
    fn drop(&mut self) { self.otp.fill(0); }
}
impl PairingOffer {
    pub fn new(desktop_pub: Vec<u8>, otp: [u8; 16], now: i64, relay: Option<(String, String)>) -> Self {
        let e_d = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new()).expect("secure ECDH key generation");
        let e_d_pub = e_d.compute_public_key().expect("ECDH public key").as_ref().to_vec();
        Self {
            desktop_pub,
            e_d_pub,
            e_d: Some(e_d),
            otp,
            exp: now.saturating_add(300),
            relay,
        }
    }
    pub fn to_url(&self) -> String {
        let mut s = format!(
            "jicho://pair?v=2&d={}&e={}&otp={}&exp={}",
            enc(&self.desktop_pub),
            enc(&self.e_d_pub),
            enc(&self.otp),
            self.exp
        );
        if let Some((url, room)) = &self.relay {
            s.push_str("&relay=");
            s.push_str(url);
            s.push_str("&room=");
            s.push_str(room);
        }
        s
    }
    pub fn parse_url(url: &str) -> Result<Self, PairingError> {
        let q = url.strip_prefix("jicho://pair?").ok_or(PairingError::Malformed)?;
        let mut fields = std::collections::HashMap::new();
        for part in q.split('&') {
            let (k, v) = part.split_once('=').ok_or(PairingError::Malformed)?;
            if fields.insert(k, v).is_some() {
                return Err(PairingError::Malformed);
            }
        }
        if fields.get("v") != Some(&"2") {
            return Err(PairingError::Malformed);
        }
        let d = dec(fields.get("d").ok_or(PairingError::Malformed)?)?;
        let e = dec(fields.get("e").ok_or(PairingError::Malformed)?)?;
        let otp = dec(fields.get("otp").ok_or(PairingError::Malformed)?)?;
        if otp.len() != 16 {
            return Err(PairingError::Malformed);
        }
        let mut o = [0; 16];
        o.copy_from_slice(&otp);
        let exp = fields
            .get("exp")
            .ok_or(PairingError::Malformed)?
            .parse()
            .map_err(|_| PairingError::Malformed)?;
        let relay = match (fields.get("relay"), fields.get("room")) {
            (Some(a), Some(b)) => Some(((*a).to_string(), (*b).to_string())),
            (None, None) => None,
            _ => return Err(PairingError::Malformed),
        };
        if fields.keys().any(|k| !["v", "d", "e", "otp", "exp", "relay", "room"].contains(k)) {
            return Err(PairingError::Malformed);
        }
        Ok(Self {
            desktop_pub: d,
            e_d_pub: e,
            e_d: None,
            otp: o,
            exp,
            relay,
        })
    }
}

pub fn sas(otp: &[u8; 16], d_pub: &[u8], phone_keys: &[u8]) -> String {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"jicho-pair-v2");
    let mut ikm = Vec::with_capacity(otp.len() + d_pub.len() + phone_keys.len());
    ikm.extend_from_slice(otp);
    ikm.extend_from_slice(d_pub);
    ikm.extend_from_slice(phone_keys);
    let prk = salt.extract(&ikm);
    let info = [b"sas".as_slice()];
    let okm = prk.expand(&info, Len(4)).expect("valid HKDF length");
    let mut out = [0; 4];
    okm.fill(&mut out).expect("valid output");
    format!("{:06}", (u32::from_be_bytes(out) % 1_000_000))
}

fn hkdf32(salt: &[u8], ikm: &[u8], info: &[u8]) -> [u8; 32] {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(ikm);
    let info_parts = [info];
    let okm = prk.expand(&info_parts, Len(32)).expect("valid HKDF length");
    let mut out = [0; 32]; okm.fill(&mut out).expect("valid output"); out
}
pub fn hello_key(otp: &[u8; 16]) -> [u8; 32] { hkdf32(b"jicho-pair", otp, b"jicho pair hello v1") }
pub fn k_dev_from_shared(shared: &[u8], otp: &[u8; 16]) -> [u8; 32] { hkdf32(otp, shared, b"jicho k_dev v1") }
pub fn welcome_mac(k_dev: &[u8; 32], device_id: &str, p_pub: &[u8]) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, k_dev);
    let mut msg = b"jicho pair welcome v1".to_vec(); msg.extend_from_slice(device_id.as_bytes()); msg.extend_from_slice(p_pub);
    hmac::sign(&key, &msg).as_ref().to_vec()
}
pub fn open_hello(sealed: &[u8], otp: &[u8; 16]) -> Result<Vec<u8>, PairingError> {
    if sealed.len() < 28 { return Err(PairingError::Malformed); }
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &hello_key(otp)).map_err(|_| PairingError::Malformed)?);
    let mut data = sealed[12..].to_vec();
    let nonce = aead::Nonce::try_assume_unique_for_key(&sealed[..12]).map_err(|_| PairingError::Malformed)?;
    let plain = key.open_in_place(nonce, aead::Aad::from(b"pair.hello.v2"), &mut data).map_err(|_| PairingError::BadKey)?;
    Ok(plain.to_vec())
}
pub fn seal_hello(plain: &[u8], otp: &[u8; 16], nonce_bytes: [u8; 12]) -> Result<Vec<u8>, PairingError> {
    let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &hello_key(otp)).map_err(|_| PairingError::Malformed)?);
    let nonce = aead::Nonce::try_assume_unique_for_key(&nonce_bytes).map_err(|_| PairingError::Malformed)?;
    let mut encrypted = plain.to_vec();
    key.seal_in_place_append_tag(nonce, aead::Aad::from(b"pair.hello.v2"), &mut encrypted).map_err(|_| PairingError::BadKey)?;
    let mut out = nonce_bytes.to_vec(); out.extend_from_slice(&encrypted); Ok(out)
}
struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct PhoneHello {
    pub p_pub: Vec<u8>,
    pub p_low_pub: Vec<u8>,
    pub e_pub: Vec<u8>,
    pub device_name: String,
    pub platform: String,
    pub push: bool,
}
/// `k_dev` is the per-device secret. It is never printed: `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub p_pub: Vec<u8>,
    pub p_low_pub: Vec<u8>,
    pub k_dev: [u8; 32],
    pub created_at: i64,
}
impl std::fmt::Debug for PairedDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairedDevice")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("platform", &self.platform)
            .field("k_dev", &"<redacted>")
            .field("created_at", &self.created_at)
            .finish()
    }
}

impl PairedDevice {
    /// Secret used to derive this device's approval push key. Never serialize or log it.
    pub fn push_device_secret(&self) -> &[u8; 32] {
        &self.k_dev
    }

    pub fn welcome_mac(&self) -> Vec<u8> { welcome_mac(&self.k_dev, &self.id, &self.p_pub) }

    pub fn approval_devices(&self) -> [Device; 2] {
        [
            Device {
                id: self.id.clone(),
                public_key: self.p_pub.clone(),
                biometric: true,
                revoked: false,
            },
            Device {
                id: format!("{}:low", self.id),
                public_key: self.p_low_pub.clone(),
                biometric: false,
                revoked: false,
            },
        ]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingError {
    Malformed,
    Expired,
    AlreadyUsed,
    BadKey,
    Random,
}

pub struct PairingSession {
    offer: PairingOffer,
    hello: Option<PhoneHello>,
    burned: bool,
    e_d: Option<agreement::EphemeralPrivateKey>,
}
impl PairingSession {
    pub fn start(mut offer: PairingOffer) -> Self {
        let e_d = offer.e_d.take();
        Self {
            e_d,
            offer,
            hello: None,
            burned: false,
        }
    }
    pub fn otp(&self) -> &[u8; 16] { &self.offer.otp }
    pub fn expires_at(&self) -> i64 { self.offer.exp }
    pub fn e_d_pub(&self) -> &[u8] { &self.offer.e_d_pub }
    pub fn receive_hello(&mut self, hello: PhoneHello, now: i64) -> Result<String, PairingError> {
        if self.burned || self.hello.is_some() {
            return Err(PairingError::AlreadyUsed);
        }
        if now >= self.offer.exp {
            self.burn();
            return Err(PairingError::Expired);
        }
        for key in [&hello.p_pub, &hello.p_low_pub, &hello.e_pub] {
            if key.len() != 65 || key[0] != 4 || !valid_p256(key) {
                self.burn();
                return Err(PairingError::BadKey);
            }
        }
        if hello.device_name.chars().count() > 64 || !matches!(hello.platform.as_str(), "android" | "ios") {
            self.burn(); return Err(PairingError::Malformed);
        }
        self.hello = Some(hello);
        let h = self.hello.as_ref().unwrap();
        let mut keys = h.p_pub.clone(); keys.extend_from_slice(&h.p_low_pub); keys.extend_from_slice(&h.e_pub);
        Ok(sas(&self.offer.otp, &self.offer.desktop_pub, &keys))
    }
    pub fn confirm(&mut self, matched: bool, now: i64) -> Result<Option<PairedDevice>, PairingError> {
        if self.burned || self.hello.is_none() {
            return Err(PairingError::AlreadyUsed);
        }
        let h = self.hello.take().unwrap();
        if !matched {
            self.burn();
            return Ok(None);
        }
        if now >= self.offer.exp {
            self.burn();
            return Err(PairingError::Expired);
        }
        let Some(private) = self.e_d.take() else { self.burn(); return Err(PairingError::AlreadyUsed) };
        let shared = match agreement::agree_ephemeral(private, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &h.e_pub), |s| s.to_vec()) {
            Ok(shared) => shared,
            Err(_) => { self.burn(); return Err(PairingError::BadKey); }
        };
        let k_dev = k_dev_from_shared(&shared, &self.offer.otp);
        self.burn();
        let mut id = [0; 16];
        SystemRandom::new().fill(&mut id).map_err(|_| PairingError::Random)?;
        Ok(Some(PairedDevice {
            id: hex(&id),
            name: h.device_name,
            platform: h.platform,
            p_pub: h.p_pub,
            p_low_pub: h.p_low_pub,
            k_dev,
            created_at: now,
        }))
    }
    /// Deterministic identifier hook for callers that already obtained 16 secure random bytes.
    pub fn confirm_with_id(&mut self, matched: bool, now: i64, id_bytes: [u8; 16]) -> Result<Option<PairedDevice>, PairingError> {
        if self.burned || self.hello.is_none() {
            return Err(PairingError::AlreadyUsed);
        }
        let h = self.hello.take().unwrap();
        if !matched {
            self.burn();
            return Ok(None);
        }
        if now >= self.offer.exp {
            self.burn();
            return Err(PairingError::Expired);
        }
        let Some(private) = self.e_d.take() else { self.burn(); return Err(PairingError::AlreadyUsed) };
        let shared = match agreement::agree_ephemeral(private, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &h.e_pub), |s| s.to_vec()) {
            Ok(shared) => shared,
            Err(_) => { self.burn(); return Err(PairingError::BadKey); }
        };
        let k_dev = k_dev_from_shared(&shared, &self.offer.otp);
        self.burn();
        Ok(Some(PairedDevice {
            id: hex(&id_bytes),
            name: h.device_name,
            platform: h.platform,
            p_pub: h.p_pub,
            p_low_pub: h.p_low_pub,
            k_dev,
            created_at: now,
        }))
    }
    fn burn(&mut self) {
        self.burned = true;
        self.offer.otp.fill(0);
        self.e_d = None;
        self.hello = None;
    }
}
fn valid_p256(k: &[u8]) -> bool {
    let rng = SystemRandom::new();
    let Ok(private) = ring::agreement::EphemeralPrivateKey::generate(&ring::agreement::ECDH_P256, &rng) else {
        return false;
    };
    ring::agreement::agree_ephemeral(
        private,
        &ring::agreement::UnparsedPublicKey::new(&ring::agreement::ECDH_P256, k),
        |_| (),
    )
    .is_ok()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn enc(b: &[u8]) -> String {
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as u32) << 16) | (((*c.get(1).unwrap_or(&0)) as u32) << 8) | (*c.get(2).unwrap_or(&0) as u32);
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        if c.len() > 1 {
            out.push(B64[((n >> 6) & 63) as usize] as char)
        }
        if c.len() > 2 {
            out.push(B64[(n & 63) as usize] as char)
        }
    }
    out
}
fn dec(s: &str) -> Result<Vec<u8>, PairingError> {
    if s.contains('=') || s.len() % 4 == 1 {
        return Err(PairingError::Malformed);
    }
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for b in s.bytes() {
        let v = B64.iter().position(|x| *x == b).ok_or(PairingError::Malformed)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8)
        }
    }
    if bits > 0 && (acc & ((1 << bits) - 1)) != 0 {
        return Err(PairingError::Malformed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    fn pubkey() -> Vec<u8> {
        let r = SystemRandom::new();
        let d = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &r).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, d.as_ref(), &r)
            .unwrap()
            .public_key()
            .as_ref()
            .to_vec()
    }
    #[test]
    fn qr_round_trip() {
        let o = PairingOffer::new(vec![4; 65], [5; 16], 100, None);
        let parsed = PairingOffer::parse_url(&o.to_url()).unwrap();
        assert_eq!(parsed.desktop_pub, o.desktop_pub);
        assert_eq!(parsed.e_d_pub, o.e_d_pub);
        assert_eq!(parsed.otp, o.otp);
        assert!(PairingOffer::parse_url("jicho://pair?v=1&d=a&otp=b&exp=3").is_err());
    }
    #[test]
    fn expired_exactly_at_boundary_is_refused() {
        let mut s = PairingSession::start(PairingOffer::new(vec![], [0; 16], 10, None));
        let h = PhoneHello {
            p_pub: pubkey(),
            p_low_pub: pubkey(),
            e_pub: pubkey(),
            device_name: "phone".into(),
            platform: "ios".into(),
            push: false,
        };
        assert_eq!(s.receive_hello(h, 310), Err(PairingError::Expired));
    }
    #[test]
    fn mismatch_burns_otp_and_second_hello_is_refused() {
        let mut s = PairingSession::start(PairingOffer::new(vec![7; 65], [8; 16], 10, None));
        let h = PhoneHello {
            p_pub: pubkey(),
            p_low_pub: pubkey(),
            e_pub: pubkey(),
            device_name: "phone".into(),
            platform: "ios".into(),
            push: false,
        };
        s.receive_hello(h.clone(), 11).unwrap();
        assert_eq!(s.confirm(false, 12).unwrap(), None);
        assert_eq!(s.confirm(true, 12), Err(PairingError::AlreadyUsed));
        let mut s = PairingSession::start(PairingOffer::new(vec![], [0; 16], 10, None));
        s.receive_hello(h.clone(), 11).unwrap();
        assert_eq!(s.receive_hello(h, 12), Err(PairingError::AlreadyUsed));
    }
    #[test]
    fn sas_changes_when_phone_key_changes() {
        let otp = [3; 16];
        assert_ne!(sas(&otp, b"d", b"p"), sas(&otp, b"d", b"q"));
    }

    #[test]
    fn sas_binds_low_risk_and_ephemeral_phone_keys() {
        let otp = [3; 16];
        let p = b"primary";
        let low = b"low";
        let eph = b"ephemeral";
        let mut all = p.to_vec(); all.extend_from_slice(low); all.extend_from_slice(eph);
        let baseline = sas(&otp, b"desktop", &all);
        let mut changed_low = p.to_vec(); changed_low.extend_from_slice(b"other-low"); changed_low.extend_from_slice(eph);
        assert_ne!(baseline, sas(&otp, b"desktop", &changed_low));
        let mut changed_eph = p.to_vec(); changed_eph.extend_from_slice(low); changed_eph.extend_from_slice(b"other-ephemeral");
        assert_ne!(baseline, sas(&otp, b"desktop", &changed_eph));
    }

    #[test]
    fn hello_seal_open_round_trip() {
        let otp = [7; 16];
        let message = br#"{"p_pub":"key"}"#;
        let sealed = seal_hello(message, &otp, [4; 12]).unwrap();
        assert_eq!(open_hello(&sealed, &otp).unwrap(), message);
        assert!(open_hello(&sealed, &[8; 16]).is_err());
    }

    #[test]
    fn ecdh_round_trip_derives_same_device_secret() {
        let offer = PairingOffer::new(vec![4; 65], [9; 16], 1, None);
        let phone = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new()).unwrap();
        let phone_pub = phone.compute_public_key().unwrap().as_ref().to_vec();
        let (phone_shared, ()) = agreement::agree_ephemeral(phone, &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &offer.e_d_pub), |s| (s.to_vec(), ())).unwrap();
        let mut session = PairingSession::start(offer);
        let hello = PhoneHello { p_pub: pubkey(), p_low_pub: pubkey(), e_pub: phone_pub, device_name: "test".into(), platform: "android".into(), push: false };
        session.receive_hello(hello, 2).unwrap();
        let paired = session.confirm(true, 3).unwrap().unwrap();
        assert_eq!(paired.k_dev, k_dev_from_shared(&phone_shared, &[9; 16]));
    }

    #[test]
    fn enrollment_vector_matches() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../tests/vectors/pairing_v2_enroll.json")).unwrap();
        let hex = |field: &str| {
            let s = v[field].as_str().unwrap();
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect::<Vec<_>>()
        };
        let otp: [u8; 16] = hex("otp").try_into().unwrap();
        let mut keys = hex("p_pub"); keys.extend_from_slice(&hex("p_low_pub")); keys.extend_from_slice(&hex("e_p_pub"));
        assert_eq!(sas(&otp, &hex("d_pub"), &keys), v["sas"].as_str().unwrap());
        assert_eq!(hello_key(&otp).as_slice(), hex("hello_key"));
        assert_eq!(k_dev_from_shared(&hex("shared"), &otp).as_slice(), hex("k_dev"));
        assert_eq!(welcome_mac(&hex("k_dev").try_into().unwrap(), v["device_id"].as_str().unwrap(), &hex("p_pub")), hex("welcome_mac"));
    }
}
