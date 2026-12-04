import CryptoKit
import Foundation

@main
enum SignedDecisionTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }

    static func main() {
        let command = "git push origin master"
        let digest = SignedDecision.inputDigest(of: command)
        check("digest is 32 bytes hex", digest.count == 64 && digest.allSatisfy(\.isHexDigit))
        check("a different command is a different digest", digest != SignedDecision.inputDigest(of: "git status"))
        let canonical = String(decoding: SignedDecision.canonical(
            approvalId: "req-1", decision: "allow", deviceId: "phone-a", inputDigest: digest, nonce: String(repeating: "ab", count: 16)
        ), as: UTF8.self)
        check("canonical key order matches jicho-core", canonical.hasPrefix("{\"approval_id\":\"req-1\",\"decision\":\"allow\",\"device_id\":\"phone-a\""))
        let quoted = String(decoding: SignedDecision.canonical(approvalId: "a\"b", decision: "deny", deviceId: "d", inputDigest: digest, nonce: "ab"), as: UTF8.self)
        check("a quote in the id is escaped", quoted.contains("a\\\"b"))

        let key = P256.Signing.PrivateKey()
        let nonce = String(repeating: "cd", count: 16)
        let message = SignedDecision.canonical(approvalId: "req-1", decision: "allow", deviceId: "phone-a", inputDigest: digest, nonce: nonce)
        let raw = (try? key.signature(for: message).rawRepresentation) ?? Data()
        let der = SignedDecision.derSignature(fromRaw: raw) ?? Data()
        let publicKey = key.publicKey.x963Representation
        let offer = SignedDecision.Offer(approvalId: "req-1", decision: "allow", deviceId: "phone-a", inputDigest: digest, nonce: nonce, scope: "once", signature: der, publicKey: publicKey)
        check("a pinned key accepts the signature", SignedDecision.check(offer, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: publicKey, usedNonces: []) == nil)
        check("an unpinned key is refused", SignedDecision.check(offer, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: nil, usedNonces: []) == .unpinned)
        check("a different pinned key is refused", SignedDecision.check(offer, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: P256.Signing.PrivateKey().publicKey.x963Representation, usedNonces: []) == .unpinned)
        var wrongDigest = offer
        wrongDigest.inputDigest = String(repeating: "ab", count: 32)
        wrongDigest.signature = SignedDecision.derSignature(fromRaw: (try? key.signature(for: SignedDecision.canonical(approvalId: "req-1", decision: "allow", deviceId: "phone-a", inputDigest: wrongDigest.inputDigest, nonce: nonce)).rawRepresentation) ?? Data()) ?? Data()
        check("a digest of another command is refused", SignedDecision.check(wrongDigest, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: publicKey, usedNonces: []) == .digest)
        check("a used nonce is refused", SignedDecision.check(offer, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: publicKey, usedNonces: [nonce]) == .reused)
        var unsigned = offer
        unsigned.signature = Data()
        check("an empty signature is refused", SignedDecision.check(unsigned, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: publicKey, usedNonces: []) == .unsigned)
        var sessionScope = offer
        sessionScope.scope = "session"
        let sessionMessage = SignedDecision.canonical(approvalId: "req-1", decision: "allow", deviceId: "phone-a", inputDigest: digest, nonce: nonce, scope: "session")
        sessionScope.signature = SignedDecision.derSignature(fromRaw: (try? key.signature(for: sessionMessage).rawRepresentation) ?? Data()) ?? Data()
        check("a scope other than once is refused", SignedDecision.check(sessionScope, command: command, expectedNonce: nonce, expectedApprovalId: "req-1", pinnedKey: publicKey, usedNonces: []) == .scope)
        check("the key fingerprint is 16 hex characters", SignedDecision.keyFingerprint(publicKey).count == 16)
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
