import Foundation
import UserNotifications

struct LocalAlerts {
    let center: UNUserNotificationCenter

    func authorize(quiet: Bool) async throws -> UNAuthorizationStatus {
        let current = await center.notificationSettings().authorizationStatus
        if current == .notDetermined || (current == .provisional && !quiet) {
            let options: UNAuthorizationOptions = quiet ? [.alert, .provisional] : [.alert, .sound]
            _ = try await center.requestAuthorization(options: options)
        }
        return await center.notificationSettings().authorizationStatus
    }

    func schedule(id: String, version: Int, date: Date) async throws {
        let settings = await center.notificationSettings()
        guard [.authorized, .provisional, .ephemeral].contains(settings.authorizationStatus) else {
            throw AlertFailure.permission
        }
        guard date > Date() else { throw AlertFailure.expired }
        let content = UNMutableNotificationContent()
        content.title = "Next"
        content.body = "Task reminder"
        content.userInfo = ["version": version]
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        let time = calendar.dateComponents([.timeZone, .year, .month, .day, .hour, .minute, .second],
                                           from: date)
        let trigger = UNCalendarNotificationTrigger(dateMatching: time, repeats: false)
        guard trigger.nextTriggerDate() != nil else { throw AlertFailure.expired }
        try await center.add(UNNotificationRequest(identifier: id, content: content, trigger: trigger))
    }

    func cancel(id: String) {
        center.removePendingNotificationRequests(withIdentifiers: [id])
        center.removeDeliveredNotifications(withIdentifiers: [id])
    }
}

enum AlertFailure: Error {
    case permission, expired
}

struct AlertRoute: Equatable {
    let id: String
    let version: Int

    init?(_ request: UNNotificationRequest) {
        guard let version = request.content.userInfo["version"] as? Int else { return nil }
        self.id = request.identifier
        self.version = version
    }
}
