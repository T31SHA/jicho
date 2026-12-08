//! End-to-end sealed approval payloads for push notifications.
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::Value;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushError {
    MissingId,
    InvalidCiphertext,
    Authentication,
    Random,
}

pub fn push_key(device_secret: &[u8]) -> [u8; 32] {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"jicho-push");
    let prk = salt.extract(device_secret);
    let okm = prk.expand(&[b"jicho push v1"], Len(32)).expect("valid HKDF output length");
    let mut out = [0; 32];
    okm.fill(&mut out).expect("valid HKDF output length");
    out
}

pub fn seal_push(
    device_secret: &[u8],
    approval_v2_json: &Value,
    rng: &dyn Fn(&mut [u8]) -> Result<(), ()>,
) -> Result<(String, String), PushError> {
    let id = approval_v2_json
        .get("approval_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(PushError::MissingId)?
        .to_string();
    let mut plain = approval_v2_json.clone();
    if let Some(obj) = plain.as_object_mut() {
        obj.remove("preview");
    }
    let mut nonce = [0; 12];
    rng(&mut nonce).map_err(|_| PushError::Random)?;
    let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, &push_key(device_secret)).map_err(|_| PushError::Authentication)?;
    let key = aead::LessSafeKey::new(unbound);
    let mut body = canonical_json(&plain).into_bytes();
    key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(id.as_bytes()), &mut body)
        .map_err(|_| PushError::Authentication)?;
    let mut bytes = nonce.to_vec();
    bytes.extend(body);
    Ok((id, encode(&bytes)))
}

pub fn seal_push_random(device_secret: &[u8], approval_v2_json: &Value) -> Result<(String, String), PushError> {
    seal_push(device_secret, approval_v2_json, &|dest| {
        SystemRandom::new().fill(dest).map_err(|_| ())
    })
}

pub fn open_push(device_secret: &[u8], id: &str, ciphertext_b64url: &str) -> Result<Value, PushError> {
    let mut bytes = decode(ciphertext_b64url).ok_or(PushError::InvalidCiphertext)?;
    if bytes.len() < 28 {
        return Err(PushError::InvalidCiphertext);
    }
    let mut nonce = [0; 12];
    nonce.copy_from_slice(&bytes[..12]);
    let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, &push_key(device_secret)).map_err(|_| PushError::Authentication)?;
    let key = aead::LessSafeKey::new(unbound);
    let plain = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(id.as_bytes()),
            &mut bytes[12..],
        )
        .map_err(|_| PushError::Authentication)?;
    serde_json::from_slice(plain).map_err(|_| PushError::Authentication)
}

/// Compact JSON with object keys sorted at every level, so the sealed bytes do not depend on
/// serde_json's `preserve_order` feature (enabled in the desktop build) and match other platforms.
pub fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", Value::String(k.clone()), canonical_json(&map[k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical_json).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

fn encode(b: &[u8]) -> String {
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as u32) << 16) | ((*c.get(1).unwrap_or(&0) as u32) << 8) | *c.get(2).unwrap_or(&0) as u32;
        o.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        o.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if c.len() > 1 {
            o.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        }
        if c.len() > 2 {
            o.push(ALPHABET[(n & 63) as usize] as char);
        }
    }
    o
}
fn decode(s: &str) -> Option<Vec<u8>> {
    if s.contains('=') || s.len() % 4 == 1 {
        return None;
    }
    let mut o = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.bytes() {
        acc = (acc << 6) | ALPHABET.iter().position(|x| *x == b)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((acc >> bits) as u8);
        }
    }
    if bits > 0 && (acc & ((1 << bits) - 1)) != 0 {
        return None;
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_strips_preview_and_binds_id() {
        let input = serde_json::json!({"type":"approval.v2","approval_id":"a1","preview":{"secret":"no"},"tool":{"name":"Bash"}});
        let (id, c) = seal_push(&[7; 32], &input, &|dest| {
            dest.copy_from_slice(&[3; 12]);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            c,
            "AwMDAwMDAwMDAwMDm3y_-PPhozqqW86lv5PiF-whFjmbtckpGxWJY6KLEOFfLoVkYBNKTmj-2RGtwZMgG3sCFjWF9YdwTLVbWd_4kbjeqDFjFhLDQRaQtrwx98E"
        );
        let opened = open_push(&[7; 32], &id, &c).unwrap();
        assert!(opened.get("preview").is_none());
        assert_eq!(opened["tool"]["name"], "Bash");
        assert_eq!(open_push(&[7; 32], "other", &c), Err(PushError::Authentication));
    }
}
