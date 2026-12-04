import Foundation
import Security

/// The iPhone's P-256 key for approval decisions. The Secure Enclave is used when
/// the device can create one. Otherwise the key is a software key in the Keychain.
/// Neither path asks for Face ID on each signature.
enum PhoneSigningKey {
    struct Material {
        let deviceId: String
        let publicKey: Data
        let hardwareBacked: Bool
        let privateKey: SecKey
    }

    private static let deviceAccount = "jichobot.phone.signing.device"
    private static let enclaveTag = Data("org.jichobot.phone.signing.enclave".utf8)
    private static let softwareTag = Data("org.jichobot.phone.signing.software".utf8)

    /// A throwaway Secure Enclave key, or nil when this process cannot create one.
    /// GitHub's macOS runners and the iOS simulator cannot, so CI does not treat that as a failure.
    static func probeEnclave() -> Data? {
        guard let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage], nil) else { return nil }
        let attrs: [String: Any] = [
            kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeySizeInBits as String: 256,
            kSecAttrTokenID as String: kSecAttrTokenIDSecureEnclave,
            kSecPrivateKeyAttrs as String: [
                kSecAttrIsPermanent as String: false,
                kSecAttrAccessControl as String: access,
            ],
        ]
        var error: Unmanaged<CFError>?
        guard let privateKey = SecKeyCreateRandomKey(attrs as CFDictionary, &error),
              let publicKey = SecKeyCopyPublicKey(privateKey),
              let external = SecKeyCopyExternalRepresentation(publicKey, nil) as Data?,
              external.count == 65, external.first == 0x04 else { return nil }
        return external
    }

    static func loadOrCreate() -> Material? {
        if let existing = load(tag: enclaveTag, hardware: true) { return existing }
        if let existing = load(tag: softwareTag, hardware: false) { return existing }
        if let created = create(enclave: true) { return created }
        return create(enclave: false)
    }

    static func sign(_ message: Data, key: SecKey) -> Data? {
        var error: Unmanaged<CFError>?
        guard let sig = SecKeyCreateSignature(key, .ecdsaSignatureMessageX962SHA256, message as CFData, &error) else { return nil }
        return sig as Data
    }

    private static func load(tag: Data, hardware: Bool) -> Material? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassKey,
            kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrApplicationTag as String: tag,
            kSecReturnRef as String: true,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess else { return nil }
        let privateKey = item as! SecKey
        guard let publicKey = SecKeyCopyPublicKey(privateKey),
              let external = SecKeyCopyExternalRepresentation(publicKey, nil) as Data?,
              external.count == 65, external.first == 0x04 else { return nil }
        return Material(deviceId: deviceId(), publicKey: external, hardwareBacked: hardware, privateKey: privateKey)
    }

    private static func create(enclave: Bool) -> Material? {
        let tag = enclave ? enclaveTag : softwareTag
        var privateAttrs: [String: Any] = [
            kSecAttrIsPermanent as String: true,
            kSecAttrApplicationTag as String: tag,
        ]
        if enclave {
            guard let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, [.privateKeyUsage], nil) else { return nil }
            privateAttrs[kSecAttrAccessControl as String] = access
        } else {
            privateAttrs[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        }
        var attrs: [String: Any] = [
            kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeySizeInBits as String: 256,
            kSecPrivateKeyAttrs as String: privateAttrs,
        ]
        if enclave {
            attrs[kSecAttrTokenID as String] = kSecAttrTokenIDSecureEnclave
        }
        var error: Unmanaged<CFError>?
        guard let privateKey = SecKeyCreateRandomKey(attrs as CFDictionary, &error) else { return nil }
        guard let publicKey = SecKeyCopyPublicKey(privateKey),
              let external = SecKeyCopyExternalRepresentation(publicKey, nil) as Data?,
              external.count == 65 else { return nil }
        return Material(deviceId: deviceId(), publicKey: external, hardwareBacked: enclave, privateKey: privateKey)
    }

    private static func deviceId() -> String {
        if let existing = password(deviceAccount), existing.isEmpty == false { return existing }
        let created = UUID().uuidString.lowercased()
        savePassword(deviceAccount, created)
        return created
    }

    private static func password(_ account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "org.jichobot.phone",
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess,
              let data = item as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private static func savePassword(_ account: String, _ value: String) {
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "org.jichobot.phone",
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(base as CFDictionary)
        var add = base
        add[kSecValueData as String] = Data(value.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        SecItemAdd(add as CFDictionary, nil)
    }
}
