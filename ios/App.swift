import UIKit
import UserNotifications

@main
final class EngineDelegate: UIResponder, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    var scene: EngineScene?
    var pendingRoute: AlertRoute?
    var received: AlertRoute?

    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        received = AlertRoute(notification.request)
        return []
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                didReceive response: UNNotificationResponse) async {
        accept(response)
    }

    func accept(_ response: UNNotificationResponse) {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return }
        pendingRoute = AlertRoute(response.notification.request)
        scene?.routeResponse()
    }

    func applicationProtectedDataWillBecomeUnavailable(_ application: UIApplication) {
        scene?.pause()
    }

    func applicationProtectedDataDidBecomeAvailable(_ application: UIApplication) {
        scene?.resume()
    }
}

private struct EngineLifecycle {
    var active = false
    var phase = ProcessInfo.processInfo.environment["NEXT_PHASE"]
    private var generation = 0
    private var running = false

    mutating func begin(unlocked: Bool) -> (Int, String)? {
        guard active, unlocked, !running, let phase else { return nil }
        generation += 1
        running = true
        return (generation, phase)
    }

    mutating func pause() {
        running = false
    }

    mutating func finish(_ request: Int, next: String?) -> Bool {
        guard running, generation == request else { return false }
        running = false
        phase = next
        return true
    }
}

final class EngineScene: UIResponder, UIWindowSceneDelegate {
    private let worker = EngineWorker()
    private var lifecycle = EngineLifecycle()
    private var work: Task<Void, Never>?

    private var delegate: EngineDelegate { UIApplication.shared.delegate as! EngineDelegate }

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
               options connectionOptions: UIScene.ConnectionOptions) {
        delegate.scene = self
        if let response = connectionOptions.notificationResponse { delegate.accept(response) }
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        lifecycle.active = true
        resume()
    }

    func sceneWillResignActive(_ scene: UIScene) {
        lifecycle.active = false
        pause()
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        if lifecycle.phase == "resume" { PlatformTrial.mark("background") }
    }

    func pause() {
        lifecycle.pause()
        work?.cancel()
        work = nil
    }

    func routeResponse() {
        guard let route = delegate.pendingRoute,
              route.id == UserDefaults.standard.string(forKey: "pendingTrial") else { return }
        pause()
        lifecycle.phase = "tap"
        resume()
    }

    private func finish(_ request: Int, next: String?) {
        if lifecycle.finish(request, next: next) { work = nil }
    }

    func resume() {
        guard let (request, phase) = lifecycle.begin(
            unlocked: UIApplication.shared.isProtectedDataAvailable
        ) else { return }
        work = Task {
            do {
                let alerts = LocalAlerts(center: .current())
                let permission = await alerts.center.notificationSettings().authorizationStatus
                try Task.checkCancellation()
                if phase == "settings" {
                    finish(request, next: "enabled")
                    await UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!)
                    return
                }
                if phase == "enabled" || phase == "disabled" {
                    let expected: UNAuthorizationStatus = phase == "enabled" ? .authorized : .denied
                    try PlatformTrial.require(permission == expected, "expected \(phase), got \(permission.rawValue)")
                    PlatformTrial.mark(phase)
                    finish(request, next: phase == "enabled" ? "disabled" : nil)
                    return
                }
                try await worker.open(phase)
                try Task.checkCancellation()
                try await PlatformTrial.check(phase, alerts: alerts, permission: permission, delegate: delegate)
                try Task.checkCancellation()
                finish(request, next: phase == "platform" ? "resume" : nil)
                if PlatformTrial.phases.contains(phase) { PlatformTrial.mark(phase) }
            } catch is CancellationError {
                finish(request, next: phase)
            } catch {
                guard !Task.isCancelled else { return }
                finish(request, next: nil)
                PlatformTrial.fail(error)
            }
        }
    }
}

actor EngineWorker {
    func open(_ phase: String) throws {
        try Task.checkCancellation()
        if phase.hasPrefix("sync-") {
            try ReplicationTrial.run(String(phase.dropFirst(5)))
            PlatformTrial.mark(phase)
        } else if PlatformTrial.phases.contains(phase) {
            try PlatformTrial.open(phase)
        } else {
            next_engine_check()
        }
    }
}
