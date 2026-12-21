import Foundation
import UserNotifications

enum PlatformTrial {
    static let phases = ["platform", "resume", "cold", "acknowledge", "missing", "deny", "allow", "tap"]
    static let run = ProcessInfo.processInfo.environment["NEXT_RUN"] ?? UserDefaults.standard.string(forKey: "pendingTrial")!
    static let root = URL.applicationSupportDirectory.appendingPathComponent(run)
    static let store = ProtectedStore(directory: root.appendingPathComponent("platform"), account: run)

    struct Failure: Error {
        let reason: String
    }

    static func require(_ condition: Bool, _ reason: String) throws {
        if !condition { throw Failure(reason: reason) }
    }

    static func fail(_ error: Error) {
        try? Data(String(describing: error).utf8).write(to: root.appendingPathComponent("failure.txt"), options: .atomic)
    }

    static func mark(_ phase: String) {
        do {
            try Data(String(getpid()).utf8).write(to: root.appendingPathComponent("\(phase).ok"), options: .atomic)
        } catch { fail(error) }
    }

    static func open(_ phase: String) throws {
        let create = ["platform", "deny", "allow"].contains(phase)
        if create {
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            do {
                _ = try store.prepare(available: false, create: true)
                throw Failure(reason: "opened while locked")
            } catch StorageFailure.locked {}
            try require(!FileManager.default.fileExists(atPath: store.directory.path), "locked store was created")
        }
        if phase == "missing" {
            do {
                _ = try store.prepare(available: true, create: true)
                throw Failure(reason: "replaced missing identity")
            } catch StorageFailure.missingIdentity { return }
        }
        let identity = try store.prepare(available: true, create: create)
        if phase == "resume" {
            let mismatch = ProtectedStore(directory: store.directory, account: run + "-other")
            _ = try mismatch.key.load(create: true)
            defer { try? mismatch.key.remove() }
            do {
                _ = try mismatch.prepare(available: true, create: false)
                throw Failure(reason: "accepted unrelated key")
            } catch StorageFailure.wrongIdentity {}
            try require(try store.prepare(available: true, create: false) == identity, "identity changed")
        }
        let first = create && !FileManager.default.fileExists(atPath: store.directory.appendingPathComponent("activity.db").path)
        next_platform_step(store.directory.path, first ? 0 : 1)
        try store.protectFiles()
        let files = FileManager.default
        let key = try store.key.load(create: false).rawRepresentation
        for file in try files.contentsOfDirectory(at: store.directory, includingPropertiesForKeys: nil) {
            let attrs = try files.attributesOfItem(atPath: file.path)
            try require(attrs[.posixPermissions] as? Int == 0o600, "file permissions")
            #if targetEnvironment(simulator)
            if attrs[.protectionKey] == nil { mark("protection-unavailable") }
            else { try require(attrs[.protectionKey] as? FileProtectionType == .complete, "file protection") }
            #else
            try require(attrs[.protectionKey] as? FileProtectionType == .complete, "file protection")
            #endif
            let data = try Data(contentsOf: file)
            try require(data.range(of: key) == nil, "private key in file")
        }
    }

    @MainActor
    static func check(_ phase: String, alerts: LocalAlerts, permission: UNAuthorizationStatus,
                      delegate: EngineDelegate) async throws {
        switch phase {
        case "allow", "deny":
            let status = try await alerts.authorize(quiet: false)
            try Task.checkCancellation()
            if phase == "deny" {
                try require(status == .denied, "expected denied permission")
                do {
                    try await alerts.schedule(id: run, version: 1, date: Date().addingTimeInterval(60))
                    throw Failure(reason: "scheduled while denied")
                } catch AlertFailure.permission {}
                try await Task.detached {
                    next_platform_step(store.directory.path, 1)
                    try store.key.remove()
                }.value
            } else {
                try require(status == .authorized, "expected full permission")
                UserDefaults.standard.set(run, forKey: "pendingTrial")
                try await alerts.schedule(id: run, version: 5, date: Date().addingTimeInterval(10))
            }
        case "tap":
            guard let route = delegate.pendingRoute, route.id == run, route.version == 5 else {
                throw Failure(reason: "stale notification response")
            }
            delegate.pendingRoute = nil
            UserDefaults.standard.removeObject(forKey: "pendingTrial")
            try await Task.detached { try store.key.remove() }.value
        case "platform":
            let status = try await alerts.authorize(quiet: true)
            try require(status == .authorized || status == .provisional, "authorization \(status.rawValue)")
            try await schedule(alerts)
            let due = Date().addingTimeInterval(12)
            try await alerts.schedule(id: run, version: 6, date: due)
            try Data(String(due.timeIntervalSince1970).utf8).write(to: root.appendingPathComponent("background-due"))
        case "resume":
            try await verifyDelivery(alerts, version: 6)
            try require(permission == .authorized || permission == .provisional, "permission on resume")
            try await alerts.schedule(id: run, version: 3, date: Date().addingTimeInterval(3))
            for _ in 0..<80 {
                if delegate.received?.id == run && delegate.received?.version == 3 { break }
                try await Task.sleep(for: .milliseconds(100))
            }
            try require(delegate.received?.version == 3, "no foreground delivery")
            try await alerts.schedule(id: run, version: 4, date: Date().addingTimeInterval(6))
        case "cold":
            try await verifyDelivery(alerts, version: 4)
        case "acknowledge":
            try await Task.detached {
                next_platform_step(store.directory.path, 2)
                try store.key.remove()
            }.value
        default: break
        }
    }

    static func verifyDelivery(_ alerts: LocalAlerts, version: Int) async throws {
        let delivered = await alerts.center.deliveredNotifications()
        guard let notification = delivered.first(where: { $0.request.identifier == run }) else {
            throw Failure(reason: "missing delivery for version \(version)")
        }
        if version == 6 {
            let marker = root.appendingPathComponent("background.ok")
            let values = try marker.resourceValues(forKeys: [.contentModificationDateKey])
            guard let entered = values.contentModificationDate, entered <= notification.date else {
                throw Failure(reason: "delivery preceded background entry")
            }
        }
        let route = AlertRoute(notification.request)
        try require(route?.version == version, "stale version")
        alerts.cancel(id: run)
        let remaining = await alerts.center.deliveredNotifications()
        try require(!remaining.contains { $0.request.identifier == run }, "failed to withdraw alert")
    }

    static func schedule(_ alerts: LocalAlerts) async throws {
        for version in [1, 2] {
            let date = Date().addingTimeInterval(Double(120 * version))
            try await alerts.schedule(id: run, version: version, date: date)
            let pending = await alerts.center.pendingNotificationRequests().filter { $0.identifier == run }
            try require(pending.count == 1 && AlertRoute(pending[0])?.version == version, "pending replacement")
            let trigger = pending[0].trigger as? UNCalendarNotificationTrigger
            guard let next = trigger?.nextTriggerDate(), abs(next.timeIntervalSince(date)) < 1 else {
                throw Failure(reason: "incorrect trigger date")
            }
        }
        alerts.cancel(id: run)
        let remaining = await alerts.center.pendingNotificationRequests()
        try require(!remaining.contains { $0.identifier == run }, "cancel")
        do {
            try await alerts.schedule(id: run, version: 0, date: .distantPast)
            throw Failure(reason: "accepted expired reminder")
        } catch AlertFailure.expired {}
    }
}
