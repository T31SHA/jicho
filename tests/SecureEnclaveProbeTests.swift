import Foundation

@main
enum SecureEnclaveProbeTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func main() {
        if let key = PhoneSigningKey.probeEnclave() {
            check("a Secure Enclave key is an uncompressed P-256 point", key.count == 65 && key.first == 0x04)
        } else {
            // GitHub's macOS runners and the iOS simulator cannot create a Secure Enclave key.
            // CI covers the software signature path in SignedDecisionTests. This probe only
            // records that the enclave was not available; it is not a failed assertion.
            print("  – Secure Enclave key was not created. This process cannot use it (CI runner or simulator). The software signature path is what CI checks.")
            check("a missing Secure Enclave is reported, not a failure", true)
        }
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
