import Foundation

/// The Live Activity relay's access key. The Worker secret `ACCESS_KEY` and this
/// value are the same string. It lives in the Keychain, never in UserDefaults.
enum LiveActivityAuth {
    static let keychainAccount = "phone-live-relay-key"

    /// 16 to 128 characters of `[A-Za-z0-9_-]`, the same alphabet as the relay.
    static func isAccessKey(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        guard (16...128).contains(bytes.count) else { return false }
        return bytes.allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A)
                || (byte >= 0x61 && byte <= 0x7A) || byte == 0x5F || byte == 0x2D
        }
    }

    /// `Authorization` value, or nil when the key is missing or not a key.
    static func authorizationValue(_ key: String?) -> String? {
        guard let key, isAccessKey(key) else { return nil }
        return "Bearer \(key)"
    }
}
