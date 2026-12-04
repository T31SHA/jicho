import Foundation

@main
enum ApprovalNonceTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func fp(_ nonce: String) -> String {
        ApprovalNonce.fingerprint(pillId: "integration_claude", sessionId: "s", tool: "Bash",
                                  command: "npm test", inputKey: "{}", nonce: nonce)
    }
    static func main() {
        let a = ApprovalNonce.make()
        let b = ApprovalNonce.make()
        check("nonce is 16 bytes hex", ApprovalNonce.isValid(a))
        check("two nonces differ", a != b)
        check("empty is not a nonce", !ApprovalNonce.isValid(""))
        check("short is not a nonce", !ApprovalNonce.isValid(String(repeating: "ab", count: 8)))
        check("uppercase is not a nonce", !ApprovalNonce.isValid(String(repeating: "AB", count: 16)))
        let same = fp(a)
        check("same request is stable", same == fp(a))
        check("a repeated command is a different request", same != fp(b))
        check("fingerprint is 32 bytes hex", same.count == 64)
        let start = Date(timeIntervalSince1970: 1_000)
        let ok = ApprovalNonce.accepts(decisionFingerprint: same, requestFingerprint: same,
                                       decidedAt: start.addingTimeInterval(2), requestStarted: start,
                                       now: start.addingTimeInterval(10))
        check("a fresh decision is accepted", ok)
        let late = ApprovalNonce.accepts(decisionFingerprint: same, requestFingerprint: same,
                                         decidedAt: start.addingTimeInterval(2), requestStarted: start,
                                         now: start.addingTimeInterval(121))
        check("an expired request is refused", !late)
        let other = ApprovalNonce.accepts(decisionFingerprint: fp(b), requestFingerprint: same,
                                          decidedAt: start, requestStarted: start, now: start)
        check("another request is refused", !other)
        let early = ApprovalNonce.accepts(decisionFingerprint: same, requestFingerprint: same,
                                          decidedAt: start.addingTimeInterval(-30), requestStarted: start,
                                          now: start.addingTimeInterval(1))
        check("a leftover decision is refused", !early)
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
