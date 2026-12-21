import CryptoKit
import Foundation
import Security

enum StorageFailure: Error {
    case locked, missingIdentity, wrongIdentity, keychain(OSStatus)
}

struct InstallationKey {
    private let query: [String: Any]

    init(account: String) {
        query = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "org.next.installation",
            kSecAttrAccount as String: account,
        ]
    }

    func load(create: Bool) throws -> Curve25519.KeyAgreement.PrivateKey {
        var request = query
        request[kSecReturnData as String] = true
        request[kSecReturnAttributes as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &result)
        if status == errSecSuccess {
            guard let item = result as? [String: Any],
                  item[kSecAttrAccessible as String] as? String == kSecAttrAccessibleWhenUnlockedThisDeviceOnly as String,
                  let data = item[kSecValueData as String] as? Data else {
                throw StorageFailure.wrongIdentity
            }
            return try Curve25519.KeyAgreement.PrivateKey(rawRepresentation: data)
        }
        guard status == errSecItemNotFound else { throw StorageFailure.keychain(status) }
        guard create else { throw StorageFailure.missingIdentity }
        let key = Curve25519.KeyAgreement.PrivateKey()
        var item = query
        item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        item[kSecValueData as String] = key.rawRepresentation
        let added = SecItemAdd(item as CFDictionary, nil)
        guard added == errSecSuccess else { throw StorageFailure.keychain(added) }
        return key
    }

    func remove() throws {
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess else { throw StorageFailure.keychain(status) }
    }
}

struct ProtectedStore {
    let directory: URL
    let key: InstallationKey

    init(directory: URL, account: String) {
        self.directory = directory
        key = InstallationKey(account: account)
    }

    func protectFiles() throws {
        let files = FileManager.default
        let entries = files.enumerator(at: directory, includingPropertiesForKeys: [.isDirectoryKey])
        guard let entries else { throw CocoaError(.fileReadUnknown) }
        for case let file as URL in entries {
            let folder = try file.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true
            try files.setAttributes([.protectionKey: FileProtectionType.complete, .posixPermissions: folder ? 0o700 : 0o600],
                                    ofItemAtPath: file.path)
        }
    }

    func prepare(available: Bool, create: Bool) throws -> Data {
        guard available else { throw StorageFailure.locked }
        let files = FileManager.default
        let binding = directory.appendingPathComponent("identity.pub")
        let exists = files.fileExists(atPath: binding.path)
        guard exists || create else { throw StorageFailure.missingIdentity }
        if !exists {
            try files.createDirectory(at: directory, withIntermediateDirectories: true,
                                      attributes: [.protectionKey: FileProtectionType.complete, .posixPermissions: 0o700])
            guard try files.contentsOfDirectory(atPath: directory.path).isEmpty else {
                throw StorageFailure.missingIdentity
            }
        }
        let publicKey = try key.load(create: !exists).publicKey.rawRepresentation
        if exists {
            guard try Data(contentsOf: binding) == publicKey else { throw StorageFailure.wrongIdentity }
        } else {
            try publicKey.write(to: binding, options: [.atomic, .completeFileProtection])
        }
        return publicKey
    }
}
