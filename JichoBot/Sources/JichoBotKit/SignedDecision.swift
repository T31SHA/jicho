import CryptoKit
import Foundation

/// A phone decision bound to one request. The signed bytes are the compact JSON
/// `jicho-core` uses: keys in order `approval_id`, `decision`, `device_id`,
/// `input_digest`, `nonce`, `scope`. The signature is P-256 ECDSA, SHA-256, DER.
enum SignedDecision {
    static func inputDigest(of command: String) -> String {
        hex(SHA256.hash(data: Data(command.utf8)))
    }

    static func canonical(approvalId: String, decision: String, deviceId: String, inputDigest: String, nonce: String, scope: String = "once") -> Data {
        let json = "{\"approval_id\":\(jsonString(approvalId)),\"decision\":\(jsonString(decision)),\"device_id\":\(jsonString(deviceId)),\"input_digest\":\(jsonString(inputDigest)),\"nonce\":\(jsonString(nonce)),\"scope\":\(jsonString(scope))}"
        return Data(json.utf8)
    }

    struct Offer {
        var approvalId: String
        var decision: String
        var deviceId: String
        var inputDigest: String
        var nonce: String
        var scope: String
        /// DER signature over `canonical`.
        var signature: Data
        /// Uncompressed P-256 point, 65 bytes, leading 0x04.
        var publicKey: Data
    }

    enum Rejection: String {
        case unsigned, digest, nonce, signature, unpinned, reused, identity, scope
    }

    /// First 16 hex characters of SHA-256 of the raw public key. The iPhone and the Mac show this same string.
    static func keyFingerprint(_ publicKey: Data) -> String {
        SHA256.hash(data: publicKey).prefix(8).map { String(format: "%02x", $0) }.joined()
    }

    /// Accepts only a signature from `pinnedKey`. A key that is merely present on the offer is not enough.
    static func check(
        _ offer: Offer,
        command: String,
        expectedNonce: String,
        expectedApprovalId: String,
        pinnedKey: Data?,
        usedNonces: Set<String>
    ) -> Rejection? {
        guard offer.signature.isEmpty == false, offer.publicKey.count == 65, offer.publicKey.first == 0x04 else { return .unsigned }
        guard offer.approvalId == expectedApprovalId, offer.approvalId.isEmpty == false else { return .identity }
        guard offer.nonce == expectedNonce, isHex(expectedNonce, count: 32) else { return .nonce }
        guard usedNonces.contains(expectedNonce) == false else { return .reused }
        guard offer.inputDigest == inputDigest(of: command) else { return .digest }
        guard offer.scope == "once" else { return .scope }
        guard let pinnedKey, pinnedKey == offer.publicKey else { return .unpinned }
        let message = canonical(approvalId: offer.approvalId, decision: offer.decision, deviceId: offer.deviceId, inputDigest: offer.inputDigest, nonce: offer.nonce, scope: offer.scope)
        guard verify(publicKey: offer.publicKey, message: message, derSignature: offer.signature) else { return .signature }
        return nil
    }

    static func verify(publicKey: Data, message: Data, derSignature: Data) -> Bool {
        guard let raw = rawSignature(fromDER: derSignature),
              let key = try? P256.Signing.PublicKey(x963Representation: publicKey),
              let signature = try? P256.Signing.ECDSASignature(rawRepresentation: raw) else { return false }
        return key.isValidSignature(signature, for: message)
    }

    static func derSignature(fromRaw raw: Data) -> Data? {
        guard raw.count == 64 else { return nil }
        let body = derInteger(Data(raw.prefix(32))) + derInteger(Data(raw.suffix(32)))
        guard body.count < 128 else { return nil }
        return Data([0x30, UInt8(body.count)]) + body
    }

    private static func derInteger(_ part: Data) -> Data {
        var body = part
        if let first = body.first, first >= 0x80 { body.insert(0, at: 0) }
        while body.count > 1, body.first == 0, body.dropFirst().first! < 0x80 { body.removeFirst() }
        return Data([0x02, UInt8(body.count)]) + body
    }

    private static func rawSignature(fromDER der: Data) -> Data? {
        var i = der.startIndex
        guard der.count > 6, der[i] == 0x30 else { return nil }
        i = der.index(after: i)
        let seqLen = Int(der[i])
        i = der.index(after: i)
        guard seqLen < 128, der.distance(from: i, to: der.endIndex) >= seqLen else { return nil }
        func integer() -> Data? {
            guard i < der.endIndex, der[i] == 0x02 else { return nil }
            i = der.index(after: i)
            let n = Int(der[i])
            i = der.index(after: i)
            guard n > 0, der.distance(from: i, to: der.endIndex) >= n else { return nil }
            let slice = der[i..<der.index(i, offsetBy: n)]
            i = der.index(i, offsetBy: n)
            var body = Data(slice)
            if body.first == 0 { body.removeFirst() }
            if body.count > 32 { return nil }
            return Data(repeating: 0, count: 32 - body.count) + body
        }
        guard let r = integer(), let s = integer() else { return nil }
        return r + s
    }

    private static func isHex(_ text: String, count: Int) -> Bool {
        text.count == count && text.utf8.allSatisfy { ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x61 && $0 <= 0x66) }
    }

    private static func jsonString(_ text: String) -> String {
        var out = "\""
        for byte in text.utf8 {
            switch byte {
            case 0x22: out += "\\\""
            case 0x5C: out += "\\\\"
            case 0x08: out += "\\b"
            case 0x0C: out += "\\f"
            case 0x0A: out += "\\n"
            case 0x0D: out += "\\r"
            case 0x09: out += "\\t"
            case 0..<0x20: out += String(format: "\\u%04x", byte)
            default: out.append(Character(UnicodeScalar(byte)))
            }
        }
        out += "\""
        return out
    }

    private static func hex(_ digest: SHA256.Digest) -> String {
        digest.map { String(format: "%02x", $0) }.joined()
    }
}
