import CryptoKit
import Foundation

/// The iPhone public key the user pinned on this Mac. It lives in the Keychain.
/// A key that only arrives in iCloud is not accepted.
@MainActor
final class PinnedPhoneKey: ObservableObject {
    static let shared = PinnedPhoneKey()
    static let account = "iphone-decision-pubkey"

    /// A key offered by a decision that is not the pinned one yet.
    @Published private(set) var offered: Data?

    private init() {}

    func pinned() -> Data? {
        guard let text = Keychain.load(key: Self.account),
              let data = Data(base64Encoded: text),
              data.count == 65, data.first == 0x04 else { return nil }
        return data
    }

    func offer(_ key: Data) {
        guard key.count == 65, key.first == 0x04, key != pinned() else { return }
        offered = key
    }

    func pinOffered() {
        guard let offered else { return }
        Keychain.save(key: Self.account, value: offered.base64EncodedString())
        self.offered = nil
    }

    var offeredFingerprint: String {
        guard let offered else { return "" }
        return SHA256.hash(data: offered).prefix(8).map { String(format: "%02x", $0) }.joined()
    }
}
