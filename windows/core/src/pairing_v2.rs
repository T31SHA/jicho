//! Pairing v2 QR, short authentication string, and in-memory pairing state.
use crate::approvals::Device;
use ring::{
    hkdf,
    rand::{SecureRandom, SystemRandom},
};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingOffer {
    pub desktop_pub: Vec<u8>,
    pub otp: [u8; 16],
    pub exp: i64,
    pub relay: Option<(String, String)>,
}
impl PairingOffer {
    pub fn new(desktop_pub: Vec<u8>, otp: [u8; 16], now: i64, relay: Option<(String, String)>) -> Self {
        Self {
            desktop_pub,
            otp,
            exp: now.saturating_add(300),
            relay,
        }
    }
    pub fn to_url(&self) -> String {
        let mut s = format!(
            "jicho://pair?v=2&d={}&otp={}&exp={}",
            enc(&self.desktop_pub),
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
        if fields.keys().any(|k| !["v", "d", "otp", "exp", "relay", "room"].contains(k)) {
            return Err(PairingError::Malformed);
        }
        Ok(Self {
            desktop_pub: d,
            otp: o,
            exp,
            relay,
        })
    }
}

pub fn sas(otp: &[u8; 16], d_pub: &[u8], p_pub: &[u8]) -> String {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"jicho-pair-v2");
    let mut ikm = Vec::with_capacity(otp.len() + d_pub.len() + p_pub.len());
    ikm.extend_from_slice(otp);
    ikm.extend_from_slice(d_pub);
    ikm.extend_from_slice(p_pub);
    let prk = salt.extract(&ikm);
    let info = [b"sas".as_slice()];
    let okm = prk.expand(&info, Len(4)).expect("valid HKDF length");
    let mut out = [0; 4];
    okm.fill(&mut out).expect("valid output");
    format!("{:06}", (u32::from_be_bytes(out) % 1_000_000))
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
    pub device_name: String,
    pub platform: String,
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
}
impl PairingSession {
    pub fn start(offer: PairingOffer) -> Self {
        Self {
            offer,
            hello: None,
            burned: false,
        }
    }
    pub fn receive_hello(&mut self, hello: PhoneHello, now: i64) -> Result<String, PairingError> {
        if self.burned || self.hello.is_some() {
            return Err(PairingError::AlreadyUsed);
        }
        if now >= self.offer.exp {
            self.burn();
            return Err(PairingError::Expired);
        }
        for key in [&hello.p_pub, &hello.p_low_pub] {
            if key.len() != 65 || key[0] != 4 || !valid_p256(key) {
                self.burn();
                return Err(PairingError::BadKey);
            }
        }
        self.hello = Some(hello);
        Ok(sas(&self.offer.otp, &self.offer.desktop_pub, &self.hello.as_ref().unwrap().p_pub))
    }
    pub fn confirm(&mut self, matched: bool, now: i64) -> Result<Option<PairedDevice>, PairingError> {
        if self.burned || self.hello.is_none() {
            return Err(PairingError::AlreadyUsed);
        }
        let h = self.hello.take().unwrap();
        self.burn();
        if !matched {
            return Ok(None);
        }
        if now >= self.offer.exp {
            return Err(PairingError::Expired);
        }
        let mut id = [0; 16];
        let mut k_dev = [0; 32];
        let rng = SystemRandom::new();
        rng.fill(&mut id).map_err(|_| PairingError::Random)?;
        rng.fill(&mut k_dev).map_err(|_| PairingError::Random)?;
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
        self.burn();
        if !matched {
            return Ok(None);
        }
        if now >= self.offer.exp {
            return Err(PairingError::Expired);
        }
        let mut k_dev = [0; 32];
        SystemRandom::new().fill(&mut k_dev).map_err(|_| PairingError::Random)?;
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
        assert_eq!(PairingOffer::parse_url(&o.to_url()).unwrap(), o);
        assert!(PairingOffer::parse_url("jicho://pair?v=1&d=a&otp=b&exp=3").is_err());
    }
    #[test]
    fn expired_exactly_at_boundary_is_refused() {
        let mut s = PairingSession::start(PairingOffer::new(vec![], [0; 16], 10, None));
        let h = PhoneHello {
            p_pub: pubkey(),
            p_low_pub: pubkey(),
            device_name: "phone".into(),
            platform: "ios".into(),
        };
        assert_eq!(s.receive_hello(h, 310), Err(PairingError::Expired));
    }
    #[test]
    fn mismatch_burns_otp_and_second_hello_is_refused() {
        let mut s = PairingSession::start(PairingOffer::new(vec![7; 65], [8; 16], 10, None));
        let h = PhoneHello {
            p_pub: pubkey(),
            p_low_pub: pubkey(),
            device_name: "phone".into(),
            platform: "ios".into(),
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
}
