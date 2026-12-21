import CoreImage
import Foundation

enum ReplicationTrial {
    static func run(_ action: String) throws {
        let root = PlatformTrial.root
        let store = ProtectedStore(directory: root.appendingPathComponent("joined"), account: root.lastPathComponent)
        let client = ReplicaClient(store: store)
        switch action {
        case "claim":
            let path = root.appendingPathComponent("qr.rgba")
            let data = try Data(contentsOf: path)
            try FileManager.default.removeItem(at: path)
            let side = Int(Double(data.count / 4).squareRoot())
            try PlatformTrial.require(side * side * 4 == data.count, "invalid raster")
            let image = CIImage(bitmapData: data, bytesPerRow: side * 4,
                                size: CGSize(width: side, height: side), format: .RGBA8,
                                colorSpace: CGColorSpaceCreateDeviceRGB())
            let code = try PairingCode(image: image)
            _ = try store.prepare(available: true, create: true)
            try client.perform("reject-invalid", ticket: code.ticket)
            let claim = try client.claim(code)
            let replay = ProtectedStore(directory: root.appendingPathComponent("replay"),
                                        account: root.lastPathComponent + "-replay")
            do {
                _ = try ReplicaClient(store: replay).claim(code)
                throw PlatformTrial.Failure(reason: "reused one-time code")
            } catch PairingError.unavailable {}
            try replay.key.remove()
            try Data(claim.peer.utf8).write(to: root.appendingPathComponent("peer"), options: .atomic)
        case "waiting", "offline", "revoked":
            let expected: ReplicaClient.Status = action == "waiting" ? .awaitingApproval :
                action == "offline" ? .disconnected : .revoked
            let status = try client.synchronize()
            try PlatformTrial.require(status == expected, "unexpected status \(status)")
            if action == "waiting" {
                let claim = try client.pendingClaim()
                try Data(claim.comparisonCode.utf8).write(to: root.appendingPathComponent("code"), options: .atomic)
            }
            if action == "offline" { try client.reopen() }
            if action == "revoked" {
                do {
                    try client.perform("open")
                    throw PlatformTrial.Failure(reason: "revoked library reopened")
                } catch PairingError.unavailable {}
                try store.key.remove()
            }
        case "bootstrap", "sync", "conflict":
            let status = try client.synchronize()
            try PlatformTrial.require(status == (action == "conflict" ? .failed : .synced), "unexpected \(status)")
        case "select":
            try client.select()
            try client.perform("scope")
        case "queue", "diverge", "resolve", "race":
            try client.reopen()
            try client.perform(action)
            if action != "resolve" { try client.perform("dirty") }
        default:
            throw PlatformTrial.Failure(reason: "unknown replication phase")
        }
        try store.protectFiles()
    }
}
