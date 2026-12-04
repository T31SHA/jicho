import CryptoKit
import Foundation
import Security

/// One random nonce per approval request. It is mixed into the fingerprint the
/// phone echoes, so a decision for this request cannot apply to the next
/// command that happens to have the same tool and input.
enum ApprovalNonce {
    static let lifetime: TimeInterval = 120

    /// 16 bytes, hex. Empty when the system RNG fails: the relay then refuses to publish.
    static func make() -> String {
        var bytes = [UInt8](repeating: 0, count: 16)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else { return "" }
        return bytes.map { String(format: "%02x", $0) }.joined()
    }

    static func isValid(_ nonce: String) -> Bool {
        guard nonce.count == 32 else { return false }
        return nonce.utf8.allSatisfy { ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x61 && $0 <= 0x66) }
    }

    static func fingerprint(pillId: String, sessionId: String, tool: String, command: String, inputKey: String, nonce: String) -> String {
        let raw = [pillId, sessionId, tool, command, inputKey, nonce].joined(separator: "\u{1F}")
        return SHA256.hash(data: Data(raw.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    /// The decision names this exact request, and the request has not expired.
    static func accepts(decisionFingerprint: String, requestFingerprint: String, decidedAt: Date, requestStarted: Date, now: Date) -> Bool {
        guard !requestFingerprint.isEmpty, decisionFingerprint == requestFingerprint else { return false }
        guard decidedAt >= requestStarted.addingTimeInterval(-5) else { return false }
        guard now >= requestStarted, now.timeIntervalSince(requestStarted) <= lifetime else { return false }
        return true
    }
}
