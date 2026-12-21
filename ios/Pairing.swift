import AVFoundation
import CoreImage
import Foundation

enum PairingError: Error {
    case cameraUnavailable, unreadableCode, unavailable, incomplete
}

struct PairingCode {
    let ticket: String

    init(text: String) throws {
        guard text.utf8.count <= 4096, !text.utf8.contains(0),
              let request = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any],
              request["host"] is [String: Any] else { throw PairingError.unreadableCode }
        ticket = text
    }

    init(image: CIImage) throws {
        let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: nil,
                                  options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
        let codes = detector?.features(in: image) ?? []
        guard codes.count == 1, let code = codes.first as? CIQRCodeFeature,
              let text = code.messageString else {
            throw PairingError.unreadableCode
        }
        try self.init(text: text)
    }
}

final class PairingScanner: NSObject, AVCaptureMetadataOutputObjectsDelegate {
    private let codes: AsyncStream<PairingCode>.Continuation

    private init(_ codes: AsyncStream<PairingCode>.Continuation) {
        self.codes = codes
    }

    static func scan(preview: (@MainActor (AVCaptureSession) -> Void)? = nil) async throws -> PairingCode {
        guard await AVCaptureDevice.requestAccess(for: .video),
              let camera = AVCaptureDevice.default(for: .video) else { throw PairingError.cameraUnavailable }
        try Task.checkCancellation()
        let session = AVCaptureSession()
        let input = try AVCaptureDeviceInput(device: camera)
        let output = AVCaptureMetadataOutput()
        guard session.canAddInput(input), session.canAddOutput(output) else { throw PairingError.cameraUnavailable }
        session.addInput(input)
        session.addOutput(output)
        guard output.availableMetadataObjectTypes.contains(.qr) else { throw PairingError.cameraUnavailable }
        output.metadataObjectTypes = [.qr]
        let (stream, codes) = AsyncStream.makeStream(of: PairingCode.self, bufferingPolicy: .bufferingOldest(1))
        let scanner = PairingScanner(codes)
        output.setMetadataObjectsDelegate(scanner, queue: DispatchQueue(label: "org.next.pairing.camera"))
        await preview?(session)
        session.startRunning()
        defer {
            session.stopRunning()
            withExtendedLifetime(scanner) {}
        }
        guard session.isRunning else { throw PairingError.cameraUnavailable }
        for await code in stream {
            try Task.checkCancellation()
            return code
        }
        throw CancellationError()
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject],
                        from connection: AVCaptureConnection) {
        guard objects.count == 1,
              let qr = objects.first as? AVMetadataMachineReadableCodeObject,
              let text = qr.stringValue, let code = try? PairingCode(text: text) else { return }
        codes.yield(code)
    }
}

struct ReplicaClient {
    struct Claim {
        let peer: String

        var comparisonCode: String {
            var code = [CChar](repeating: 0, count: 13)
            next_pairing_code(peer, &code)
            return String(cString: code)
        }
    }

    enum Status: Int {
        case synced, failed, pending, awaitingApproval, disconnected, revoked
    }

    let store: ProtectedStore
    private var selection: URL { store.directory.appendingPathComponent("selected") }
    var selected: Bool { FileManager.default.fileExists(atPath: selection.path) }
    func deselect() throws {
        if selected { try FileManager.default.removeItem(at: selection) }
    }

    func scanAndClaim() async throws -> Claim {
        let code = try await PairingScanner.scan()
        return try claim(code)
    }

    func claim(_ code: PairingCode) throws -> Claim {
        try Task.checkCancellation()
        _ = try store.prepare(available: true, create: true)
        try perform("claim", ticket: code.ticket)
        return try pendingClaim()
    }

    func pendingClaim() throws -> Claim {
        try perform("pending")
        let identity = try store.prepare(available: true, create: false)
        return Claim(peer: identity.map { String(format: "%02x", $0) }.joined())
    }

    func synchronize() throws -> Status {
        let result = try perform("pull")
        guard let status = Status(rawValue: result) else { throw PairingError.incomplete }
        if status == .revoked && FileManager.default.fileExists(atPath: selection.path) {
            try FileManager.default.removeItem(at: selection)
        }
        return status
    }

    func select() throws {
        try perform("open")
        try Task.checkCancellation()
        try Data("replica.db".utf8).write(to: selection, options: [.atomic, .completeFileProtection])
    }

    func reopen() throws {
        guard try Data(contentsOf: selection) == Data("replica.db".utf8) else { throw PairingError.unavailable }
        try perform("open")
    }

    @discardableResult
    func perform(_ action: String, ticket: String = "") throws -> Int {
        try Task.checkCancellation()
        let identity = try store.prepare(available: true, create: false)
        let key = try store.key.load(create: false)
        let status = identity.withUnsafeBytes { publicBytes in
            key.rawRepresentation.withUnsafeBytes { privateBytes in
                next_replica(store.directory.path, publicBytes.bindMemory(to: UInt8.self).baseAddress,
                             privateBytes.bindMemory(to: UInt8.self).baseAddress, action, ticket) { Task.isCancelled }
            }
        }
        try Task.checkCancellation()
        guard status >= 0 else { throw PairingError.unavailable }
        return Int(status)
    }
}
