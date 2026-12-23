import UIKit
import UserNotifications

#if NEXT_TESTS && !targetEnvironment(simulator)
  #error("Next fixtures require the iOS simulator")
#endif

@main
final class NextDelegate: UIResponder, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  #if NEXT_APNS_PROBE
    private var probeRequested = ProcessInfo.processInfo.arguments.contains("-nextPushProbe")
    private var registering = false

    func startPushProbe() {
      guard probeRequested, scene?.ready == true,
        scene?.window?.windowScene?.activationState == .foregroundActive else { return }
      probeRequested = false
      Task {
        do {
          guard try await LocalAlerts(center: .current()).authorize(quiet: false) == .authorized
          else {
            showProbe("Allow alerts in Settings, then relaunch the probe.")
            return
          }
          registering = true
          UIApplication.shared.registerForRemoteNotifications()
        } catch {
          showProbe(error.localizedDescription)
        }
      }
    }

  #endif
    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
      #if NEXT_APNS_PROBE
      guard registering else { return }
      registering = false
      showProbe("Copy the device token for Apple’s sandbox console. The clipboard expires in two minutes.",
                token: token.map { String(format: "%02x", $0) }.joined())
      #else
      scene?.uploadAlerts(token)
      #endif
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
      #if NEXT_APNS_PROBE
      guard registering else { return }
      registering = false
      showProbe(error.localizedDescription)
      #else
      scene?.event("push-status:Registration failed. Reopen Next to retry.")
      #endif
    }

  #if NEXT_APNS_PROBE
    private func showProbe(_ message: String, token: String? = nil) {
      let alert = UIAlertController(title: "APNs sandbox", message: message, preferredStyle: .alert)
      if let token {
        alert.addAction(UIAlertAction(title: "Copy token", style: .default) { _ in
          UIPasteboard.general.setItems([["public.utf8-plain-text": token]],
                                        options: [.expirationDate: Date().addingTimeInterval(120)])
        })
      }
      alert.addAction(UIAlertAction(title: "Close", style: .cancel))
      scene?.window?.rootViewController?.present(alert, animated: true)
    }
  #endif
  var route: AlertRoute?
  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    UNUserNotificationCenter.current().delegate = self
    return true
  }
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
  ) async {
    if response.actionIdentifier == UNNotificationDefaultActionIdentifier {
      route = AlertRoute(response.notification.request)
      scene?.route()
    }
  }
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification
  ) async -> UNNotificationPresentationOptions {
    [.banner, .list]
  }
  weak var scene: NextScene?
  func applicationProtectedDataDidBecomeAvailable(_ application: UIApplication) { scene?.open() }
  func applicationProtectedDataWillBecomeUnavailable(_ application: UIApplication) { scene?.lock() }
}

final class NextScene: UIResponder, UIWindowSceneDelegate, UIGestureRecognizerDelegate {
  private static let quickEntryShortcut = "org.next.quick-entry"
  private var pendingQuickEntry = false
  var window: UIWindow?
  var handle: UnsafeMutableRawPointer?
  var generation: UInt64 = 0
  var replica = false
  var syncing: Task<Void, Never>?
  var refresh: Task<Void, Never>?
  var pullDistance = 0
  let pullFeedback = UISelectionFeedbackGenerator()
  let completionFeedback = UIImpactFeedbackGenerator(style: .medium)
  var planning: Task<Void, Never>?
  var alertUpload: Task<Void, Never>?
  var alertRevision = 0
  var plan: [Occurrence] = []
  var ready = false
  var notice: String?
  private var preparing = false

  var appearance: String {
    UserDefaults.standard.string(forKey: "next.appearance") ?? "System"
  }

  func updateAppearance(_ value: String) {
    let style: UIUserInterfaceStyle
    switch value {
    case "Light": style = .light
    case "Dark": style = .dark
    case "System": style = .unspecified
    default: return
    }
    UserDefaults.standard.set(value, forKey: "next.appearance")
    window?.overrideUserInterfaceStyle = style
    event("appearance:" + value)
  }
  #if NEXT_TESTS
    private let scrollPerformance = ScrollPerformance()
  #endif

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    let delegate = UIApplication.shared.delegate as? NextDelegate
    delegate?.scene = self
    pendingQuickEntry = connectionOptions.shortcutItem?.type == Self.quickEntryShortcut
    if let response = connectionOptions.notificationResponse,
      response.actionIdentifier == UNNotificationDefaultActionIdentifier
    {
      delegate?.route = AlertRoute(response.notification.request)
    }
    let window = UIWindow(windowScene: scene)
    self.window = window
    updateAppearance(appearance)
    lock()
    window.makeKeyAndVisible()
    open()
  }

  func windowScene(
    _ windowScene: UIWindowScene, performActionFor shortcutItem: UIApplicationShortcutItem,
    completionHandler: @escaping (Bool) -> Void
  ) {
    guard shortcutItem.type == Self.quickEntryShortcut else {
      completionHandler(false)
      return
    }
    pendingQuickEntry = true
    deliverQuickEntry()
    completionHandler(true)
  }

  func deliverQuickEntry() {
    guard ready, pendingQuickEntry else { return }
    pendingQuickEntry = false
    event("quick-entry")
  }

  func lock() {
    alertRevision += 1
    generation &+= 1
    ready = false
    syncing?.cancel()
    syncing = nil
    refresh?.cancel()
    planning?.cancel()
    plan = []
    if let handle { next_release(handle) }
    handle = nil
    let controller = UIViewController()
    controller.view.backgroundColor = .systemBackground
    let button = UIButton(type: .system)
    button.setTitle("Open Next", for: .normal)
    button.addTarget(self, action: #selector(open), for: .touchUpInside)
    button.frame = controller.view.bounds
    button.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    controller.view.addSubview(button)
    window?.rootViewController = controller
  }

  func sceneDidDisconnect(_ scene: UIScene) { lock() }

  @objc func open() {
    guard !preparing, handle == nil, UIApplication.shared.isProtectedDataAvailable else { return }
    preparing = true
    let token = generation
    #if NEXT_TESTS
      let arguments = ProcessInfo.processInfo.arguments
      let directory = arguments.contains("-navigation") ? "Navigation" :
        arguments.contains("-policySettings") ? "PolicySettings" :
        arguments.contains("-feedback") ? "Feedback" :
        arguments.contains("-taskDetail") ? "TaskDetail" :
        arguments.contains("-emptyNext") ? "EmptyNext" :
        arguments.contains("-reviewPerformance") ? "ReviewPerformance" :
        arguments.contains("-threadSeen") ? "ThreadSeen" :
        arguments.contains("-ordering") ? "Ordering" :
        arguments.contains("-parity") ? "Parity" :
        arguments.contains("-recovery") ? "Recovery" :
        arguments.contains("-projectCopy") ? "Work" :
        arguments.contains("-attention") ? "Attention" :
        arguments.contains("-visual") ? "Visual" :
        arguments.contains("-captureDestinations") ? "CaptureDestinations" :
        arguments.contains("-writeRecovery") ? "WriteRecovery" : "Next"
    #else
      let directory = "Next"
    #endif
    let url = URL.applicationSupportDirectory.appending(path: directory)
    let account = Bundle.main.bundleIdentifier!
    Task { [self] in
      defer { preparing = false }
      do {
        let client = self.client
        let paired = try await Task.detached {
          let store = ProtectedStore(directory: url, account: account)
          _ = try store.prepare(available: true, create: true)
          try store.protectFiles()
          if client.selected {
            try client.reopen()
            try client.store.protectFiles()
            return true
          }
          return false
        }.value
        guard generation == token else { return }
        replica = paired
        let db =
          paired
          ? client.store.directory.appending(path: "replica.db") : url.appending(path: "tasks.db")
        guard UIApplication.shared.isProtectedDataAvailable, window?.windowScene != nil,
          let pointer = next_open(
            db.path, &handle, generation, replica,
            { token, value in
              let command = String(cString: value)
              DispatchQueue.main.async {
                guard let scene = (UIApplication.shared.delegate as? NextDelegate)?.scene,
                  token == scene.generation
                else { return }
                scene.receive(command)
              }
            })
        else { return }
        let controller = UIViewController()
        controller.view = Unmanaged<UIView>.fromOpaque(pointer).takeRetainedValue()
        // Keep Rune's row lift alive when the large content viewer recognizes a hold.
        for case let viewer as UILargeContentViewerInteraction in controller.view.interactions {
          viewer.gestureRecognizerForExclusionRelationship.cancelsTouchesInView = false
        }
        let back = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(swipe(_:)))
        back.edges = .left
        controller.view.addGestureRecognizer(back)
        let pull = UIPanGestureRecognizer(target: self, action: #selector(pulled(_:)))
        #if NEXT_TESTS
          if ProcessInfo.processInfo.environment["NEXT_FAULT"] == "performance" {
            pull.addTarget(scrollPerformance, action: #selector(ScrollPerformance.drag(_:)))
          }
        #endif
        pull.delegate = self
        pull.cancelsTouchesInView = false
        controller.view.addGestureRecognizer(pull)
        window?.rootViewController = controller
        resume()
      } catch {
        guard generation == token else { return }
        let alert = UIAlertController(
          title: "Library unavailable",
          message: "Check that your iPhone is unlocked and try again.", preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        if client.selected {
          alert.addAction(
            UIAlertAction(title: "On this iPhone", style: .default) { [weak self] _ in
              self?.receive("local")
            })
        }
        window?.rootViewController?.present(alert, animated: true)
      }
    }
  }

  @objc private func swipe(_ gesture: UIScreenEdgePanGestureRecognizer) {
    if gesture.state == .ended, gesture.translation(in: gesture.view).x > 70, let handle {
      next_back(handle)
    }
  }
}
