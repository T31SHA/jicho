// Minisign verification for Windows and Linux updates.
//
// The install path checks GitHub's SHA-256 and then this signature. The public
// key is compiled in from `update.pub`. Until the owner replaces that file,
// it is not a key and the updater refuses to install.
//
// Only prehashed signatures are accepted (`ED`, BLAKE2b-512 then Ed25519),
// which is what `minisign -S` writes by default. Legacy `Ed` signatures,
// which sign the raw file, are rejected.

use std::io::Read;
use std::path::Path;

use blake2::digest::Digest;
use blake2::Blake2b512;
use ring::signature::{UnparsedPublicKey, ED25519};

const PREHASHED: [u8; 2] = *b"ED";
const PUB_ALG: [u8; 2] = *b"Ed";
const COMMENT_PREFIX: &str = "trusted comment: ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    key_id: [u8; 8],
    public: [u8; 32],
}

/// The key compiled into this build. Not a key until `update.pub` is replaced.
pub const UPDATE_PUBKEY: &str = include_str!("../update.pub");

pub fn configured_pubkey() -> Result<PublicKey, String> {
    parse_public_key(UPDATE_PUBKEY)
}

pub fn parse_public_key(text: &str) -> Result<PublicKey, String> {
    let line = text.lines().find(|line| !line.trim().is_empty() && !line.starts_with("untrusted comment:")).ok_or("no public key")?;
    let raw = b64_decode(line.trim()).ok_or("public key is not base64")?;
    if raw.len() != 42 || raw[0..2] != PUB_ALG {
        return Err("public key is not a minisign Ed25519 key".into());
    }
    let mut key_id = [0u8; 8];
    let mut public = [0u8; 32];
    key_id.copy_from_slice(&raw[2..10]);
    public.copy_from_slice(&raw[10..42]);
    Ok(PublicKey { key_id, public })
}

/// Verify `path` against a minisign signature. When the trusted comment names a
/// file (`file:<name>`, which `minisign -S` writes by default), that name must
/// be `asset_name`.
pub fn verify_file(pubkey: &PublicKey, path: &Path, signature_text: &str, asset_name: &str) -> Result<(), String> {
    let signature = parse_signature(signature_text)?;
    if signature.key_id != pubkey.key_id {
        return Err("signature was made by a different key".into());
    }
    if let Some(name) = comment_file(&signature.trusted) {
        if name != asset_name {
            return Err("signature is for a different file".into());
        }
    }
    let hash = hash_file(path)?;
    verify_ed25519(&pubkey.public, &hash, &signature.signature)?;
    let mut comment_message = Vec::with_capacity(64 + signature.trusted.len());
    comment_message.extend_from_slice(&signature.signature);
    comment_message.extend_from_slice(signature.trusted.as_bytes());
    verify_ed25519(&pubkey.public, &comment_message, &signature.global)?;
    Ok(())
}

struct Signature {
    key_id: [u8; 8],
    signature: [u8; 64],
    trusted: String,
    global: [u8; 64],
}

fn parse_signature(text: &str) -> Result<Signature, String> {
    let lines: Vec<&str> = text.lines().map(|line| line.trim_end_matches('\r')).filter(|line| !line.is_empty()).collect();
    if lines.len() < 4 {
        return Err("signature file is incomplete".into());
    }
    let raw = b64_decode(lines[1].trim()).ok_or("signature is not base64")?;
    if raw.len() != 74 {
        return Err("signature has the wrong length".into());
    }
    if raw[0..2] != PREHASHED {
        return Err("only prehashed minisign signatures are accepted".into());
    }
    let trusted_line = lines[2];
    let Some(trusted) = trusted_line.strip_prefix(COMMENT_PREFIX) else {
        return Err("signature has no trusted comment".into());
    };
    if trusted.is_empty() {
        return Err("trusted comment is empty".into());
    }
    let global_raw = b64_decode(lines[3].trim()).ok_or("comment signature is not base64")?;
    if global_raw.len() != 64 {
        return Err("comment signature has the wrong length".into());
    }
    let mut key_id = [0u8; 8];
    let mut signature = [0u8; 64];
    let mut global = [0u8; 64];
    key_id.copy_from_slice(&raw[2..10]);
    signature.copy_from_slice(&raw[10..74]);
    global.copy_from_slice(&global_raw);
    Ok(Signature { key_id, signature, trusted: trusted.to_string(), global })
}

fn comment_file(trusted: &str) -> Option<&str> {
    let rest = trusted.split("file:").nth(1)?;
    let name = rest.split(['\t', ' ', '\n']).next().filter(|name| !name.is_empty())?;
    Some(name)
}

fn hash_file(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = std::fs::File::open(path).map_err(|_| "could not read the download".to_string())?;
    let mut hasher = Blake2b512::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|_| "could not read the download".to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_vec())
}

fn verify_ed25519(public: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> Result<(), String> {
    UnparsedPublicKey::new(&ED25519, public.as_slice())
        .verify(message, signature)
        .map_err(|_| "signature does not match".to_string())
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let (a, b) = (val(chunk[0])?, val(chunk[1])?);
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        if c_pad && !d_pad {
            return None;
        }
        let c = if c_pad { 0 } else { val(chunk[2])? };
        let d = if d_pad { 0 } else { val(chunk[3])? };
        out.push((a << 2) | (b >> 4));
        if !c_pad {
            out.push((b << 4) | (c >> 2));
        }
        if !d_pad {
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    struct Signed {
        pubkey_text: String,
        signature_text: String,
    }

    fn sign(file: &[u8], asset_name: &str, trusted: Option<&str>) -> Signed {
        let rng = SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let public = pair.public_key().as_ref().to_vec();
        let key_id = [7u8, 7, 7, 7, 1, 2, 3, 4];
        let mut hash = Blake2b512::new();
        hash.update(file);
        let digest = hash.finalize();
        let signature = pair.sign(&digest);
        let trusted = trusted.unwrap_or(&format!("timestamp:1700000000\tfile:{asset_name}\thashed")).to_string();
        let mut comment_message = signature.as_ref().to_vec();
        comment_message.extend_from_slice(trusted.as_bytes());
        let global = pair.sign(&comment_message);
        let mut sig_raw = Vec::new();
        sig_raw.extend_from_slice(&PREHASHED);
        sig_raw.extend_from_slice(&key_id);
        sig_raw.extend_from_slice(signature.as_ref());
        let mut pub_raw = Vec::new();
        pub_raw.extend_from_slice(&PUB_ALG);
        pub_raw.extend_from_slice(&key_id);
        pub_raw.extend_from_slice(&public);
        Signed {
            pubkey_text: format!("untrusted comment: test key\n{}\n", b64_encode(&pub_raw)),
            signature_text: format!(
                "untrusted comment: test signature\n{}\ntrusted comment: {}\n{}\n",
                b64_encode(&sig_raw),
                trusted,
                b64_encode(global.as_ref())
            ),
        }
    }

    fn b64_encode(bytes: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        let mut i = 0;
        while i + 3 <= bytes.len() {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(T[((n >> 6) & 63) as usize] as char);
            out.push(T[(n & 63) as usize] as char);
            i += 3;
        }
        if bytes.len() - i == 1 {
            let n = (bytes[i] as u32) << 16;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        } else if bytes.len() - i == 2 {
            let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(T[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        out
    }

    fn write_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_shipped_public_key_is_not_configured_yet() {
        assert!(UPDATE_PUBKEY.contains("UNCONFIGURED"));
        assert!(configured_pubkey().is_err());
    }

    #[test]
    fn a_prehashed_signature_verifies_and_rejects_tampering() {
        let dir = std::env::temp_dir().join(format!("jichobot-minisign-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = b"jichobot-installer-bytes";
        let path = write_file(&dir, "JichoBot-setup.exe", bytes);
        let signed = sign(bytes, "JichoBot-setup.exe", None);
        let key = parse_public_key(&signed.pubkey_text).unwrap();
        assert!(verify_file(&key, &path, &signed.signature_text, "JichoBot-setup.exe").is_ok());

        let other = write_file(&dir, "other.exe", b"jichobot-installer-bytez");
        assert!(verify_file(&key, &other, &signed.signature_text, "other.exe").is_err());
        assert!(verify_file(&key, &path, &signed.signature_text, "other.exe").is_err(), "file name in the comment");

        let mut flipped = signed.signature_text.clone();
        flipped = flipped.replacen("trusted comment: timestamp", "trusted comment: timestamq", 1);
        assert!(verify_file(&key, &path, &flipped, "JichoBot-setup.exe").is_err(), "trusted comment is signed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_raw_signature_is_rejected() {
        let signed = sign(b"abc", "a.exe", None);
        let mut lines: Vec<String> = signed.signature_text.lines().map(|l| l.to_string()).collect();
        let mut raw = b64_decode(&lines[1]).unwrap();
        raw[0] = b'E';
        raw[1] = b'd';
        lines[1] = b64_encode(&raw);
        let text = lines.join("\n");
        let key = parse_public_key(&signed.pubkey_text).unwrap();
        let dir = std::env::temp_dir().join(format!("jichobot-minisign-legacy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_file(&dir, "a.exe", b"abc");
        let err = verify_file(&key, &path, &text, "a.exe").unwrap_err();
        assert!(err.contains("prehashed"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
