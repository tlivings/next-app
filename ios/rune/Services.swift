import AVFoundation
import CoreImage
import UIKit
import UserNotifications

struct Occurrence: Decodable {
  let id: String
  let ms: Int64
  let version: Int
  var date: Date { Date(timeIntervalSince1970: Double(ms) / 1000) }
}

extension NextScene {
  var client: ReplicaClient {
    ReplicaClient(
      store: ProtectedStore(
        directory: URL.applicationSupportDirectory.appending(path: "Joined"),
        account: Bundle.main.bundleIdentifier! + ".joined"))
  }

  func event(_ message: String) {
    if let handle { next_event(handle, message) }
  }

  func route() {
    guard ready, let delegate = UIApplication.shared.delegate as? NextDelegate,
      let route = delegate.route
    else { return }
    delegate.route = nil
    if !replica { event("route:\(route.id):\(route.version)") }
  }

  func sceneDidBecomeActive(_ scene: UIScene) {
    resume()
    if ready { refreshAlerts() }
    #if NEXT_APNS_PROBE
      (UIApplication.shared.delegate as? NextDelegate)?.startPushProbe()
    #endif
  }
  func sceneDidEnterBackground(_ scene: UIScene) {
    refresh?.cancel()
    syncing?.cancel()
  }

  func resume() {
    guard handle != nil else { return }
    refresh?.cancel()
    event("foreground")
    #if NEXT_TESTS
      if ProcessInfo.processInfo.arguments.contains("-manualSync") { return }
    #endif
    refresh = Task {
      while !Task.isCancelled {
        do { try await Task.sleep(for: .seconds(30)) } catch { return }
        guard window?.windowScene?.activationState == .foregroundActive else { continue }
        event("foreground")
      }
    }
  }

  @objc func pulled(_ gesture: UIPanGestureRecognizer) {
    let delta = gesture.translation(in: gesture.view)
    let distance = delta.y > abs(delta.x) * 1.5 ? min(Int(delta.y), 240) : 0
    switch gesture.state {
    case .began:
      pullDistance = 0
      if delta.y > abs(delta.x) { pullFeedback.prepare() }
      event("drag")
    case .changed where distance != pullDistance:
      pullDistance = distance
      event("pull-distance:\(distance)")
    case .ended:
      event(distance >= 60 ? "pull" : "cancel-pull")
    case .cancelled, .failed: event("cancel-pull")
    default: break
    }
  }

  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool { true }

  func receive(_ command: String) {
    switch command {
    case "pull-haptic": pullFeedback.selectionChanged()
    case "completion-haptic": completionFeedback.impactOccurred()
    case _ where command.hasPrefix("expire-undo:") || command.hasPrefix("expire-pull:"):
      let token = generation
      let delay = command.hasPrefix("expire-undo:") ? (UIAccessibility.isVoiceOverRunning ? 10.0 : 4.0) : 1.5
      DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
        guard let self, generation == token else { return }
        event(command)
      }
    case "scan": scan()
    case "sync": synchronize()
    case "stop-sync": syncing?.cancel()
    case "enable":
      UserDefaults.standard.set(4, forKey: "next.localAlerts")
      refreshAlerts(prompt: true)
    case "alert-handle": editAlertHandle(enable: false)
    case _ where command.hasPrefix("alert-toggle:"):
      if let bit = Int(command.dropFirst("alert-toggle:".count)), [1,2,4].contains(bit) {
        toggleAlert(bit)
      }
    case "settings":
      if let url = URL(string: UIApplication.openSettingsURLString) {
        UIApplication.shared.open(url)
      }
    case "local":
      do {
        try client.deselect()
        lock()
        open()
      } catch { event("error:Could not switch libraries.") }
    case "capture-date":
      showReminder(day: true, contextual: true, saved: "")
    default:
      if let separator = command.firstIndex(of: ":") {
        let action = command[..<separator]
        if action == "date" || action == "day" {
          showReminder(
            day: action == "day", contextual: false,
            saved: String(command[command.index(after: separator)...]))
          return
        }
      }
      if command.hasPrefix("appearance:") {
        updateAppearance(String(command.dropFirst("appearance:".count)))
      }
      if command.hasPrefix("copy:") {
        UIPasteboard.general.string = String(command.dropFirst(5))
        #if NEXT_TESTS
          let arguments = ProcessInfo.processInfo.arguments
          if let check = arguments.contains("-attention") ? "copy-check.txt"
            : arguments.contains("-projectCopy") ? "project-copy-check.txt" : nil,
            let value = UIPasteboard.general.string {
            try? Data(value.utf8).write(
              to: URL.applicationSupportDirectory.appending(path: check))
          }
        #endif
      }
      if command.hasPrefix("plan:"),
        let items = try? JSONDecoder().decode(
          [Occurrence].self, from: Data(command.dropFirst(5).utf8))
      {
        if !ready {
          ready = true
          refreshAlerts()
          #if NEXT_APNS_PROBE
            (UIApplication.shared.delegate as? NextDelegate)?.startPushProbe()
          #endif
          event("appearance:" + appearance)
          if replica, let lastSync = UserDefaults.standard.object(forKey: "next.replicaLastSync") as? Date {
            publishSyncTime(lastSync)
          }
          if let notice {
            event("notice:" + notice)
            self.notice = nil
          }
          if !replica { restoreClaim() }
          route()
          deliverQuickEntry()
        }
        plan = items
        reconcile()
      }
    }
  }

  private func showReminder(day: Bool, contextual: Bool, saved: String) {
    let picker = WhenController()
    picker.day = day
    picker.initialValue = saved
    picker.allowsTimeChoice = contextual
    let prefix = contextual ? "capture-date:" : "date:"
    picker.submit = { [weak self] in self?.event(prefix + $0) }
    if contextual { picker.cancel = { [weak self] in self?.event(prefix) } }
    picker.presentationController?.delegate = picker
    window?.rootViewController?.present(picker, animated: true)
  }

  private func restoreClaim() {
    let client = client
    let token = generation
    guard FileManager.default.fileExists(atPath: client.store.directory.path) else { return }
    Task {
      let code = await Task.detached { () -> String? in
        if let code = try? client.pendingClaim().comparisonCode { return code }
        return (try? client.perform("open")) != nil ? "Approved" : nil
      }.value
      guard token == generation else { return }
      if let code { event("claim:" + code) }
    }
  }

  private func scan() {
    guard syncing == nil else { return }
    let token = generation
    let client = client
    let camera = CameraController()
    camera.stop = { [weak self] in self?.syncing?.cancel() }
    window?.rootViewController?.present(camera, animated: true)
    let work = Task.detached { () throws -> String in
      let code: PairingCode
      #if NEXT_TESTS
        let file = URL.applicationSupportDirectory.appending(path: "qr.rgba")
        if FileManager.default.fileExists(atPath: file.path) {
          let pixels = try Data(contentsOf: file)
          try FileManager.default.removeItem(at: file)
          let side = Int(Double(pixels.count / 4).squareRoot())
          guard side * side * 4 == pixels.count else { throw PairingError.unreadableCode }
          code = try PairingCode(
            image: CIImage(
              bitmapData: pixels, bytesPerRow: side * 4,
              size: CGSize(width: side, height: side), format: .RGBA8,
              colorSpace: CGColorSpaceCreateDeviceRGB()))
        } else {
          code = try await PairingScanner.scan { camera.show($0) }
        }
      #else
        code = try await PairingScanner.scan { camera.show($0) }
      #endif
      let comparison = try client.claim(code).comparisonCode
      #if NEXT_TESTS
        try comparison.write(
          to: URL.applicationSupportDirectory.appending(path: "code"), atomically: true,
          encoding: .utf8)
      #endif
      return comparison
    }
    syncing = Task {
      let result = await withTaskCancellationHandler(
        operation: { await work.result }, onCancel: { work.cancel() })
      guard generation == token else { return }
      syncing = nil
      camera.dismiss(animated: true)
      switch result {
      case .success(let code): event("claim:" + code)
      case .failure: event("error:Scan stopped. Check camera access or request a fresh code.")
      }
    }
  }

  private func synchronize() {
    guard syncing == nil else { return }
    event("syncing")
    let token = generation
    let client = client
    let joining = !replica
    let work = Task.detached {
      let status = try client.synchronize()
      if joining && status == .synced { try client.select() }
      return status
    }
    syncing = Task {
      let result = await withTaskCancellationHandler(
        operation: { await work.result }, onCancel: { work.cancel() })
      guard generation == token else { return }
      syncing = nil
      if case .success(.synced) = result {
        let date = Date()
        UserDefaults.standard.set(date, forKey: "next.replicaLastSync")
        publishSyncTime(date)
      }
      switch result {
      case .success(.revoked):
        lock()
        notice = "Access revoked. This iPhone is using its own library."
        open()
      case .success(.synced) where joining:
        lock()
        open()
      case .success(.synced):
        event("synced")
        if UserDefaults.standard.bool(forKey: "next.pushPending") { refreshAlerts() }
      case .success(.pending): event("pending")
      case .success(.awaitingApproval): event("approval")
      case _ where Task.isCancelled: event("stopped")
      case .success(.disconnected): event("offline")
      default: event("failed")
      }
    }
  }

  private func publishSyncTime(_ date: Date) {
    event("last-sync:" + date.formatted(date: .abbreviated, time: .shortened))
  }

  private func reconcile(prompt: Bool = false) {
    let previous = planning
    let desired = replica || alertMask & 4 == 0 ? [] : plan
    let token = generation
    planning = Task {
      await previous?.value
      guard token == generation, !Task.isCancelled else { return }
      let alerts = LocalAlerts(center: .current())
      if prompt && !replica { _ = try? await alerts.authorize(quiet: false) }
      let auth = await alerts.center.notificationSettings().authorizationStatus
      let allowed = [.authorized, .provisional, .ephemeral].contains(auth)
      let future = desired.filter { $0.date > Date() }.sorted { $0.ms < $1.ms }
      let targets = allowed ? Array(future.prefix(60)) : []
      let pending = await alerts.center.pendingNotificationRequests()
      let delivered = await alerts.center.deliveredNotifications()
      guard generation == token, !Task.isCancelled else { return }
      for request in pending where !targets.contains(where: { $0.matches(request) }) {
        alerts.cancel(id: request.identifier)
      }
      for notification in delivered
      where !(notification.request.trigger is UNPushNotificationTrigger)
        && !desired.contains(where: { $0.matches(notification.request) }) {
        alerts.center.removeDeliveredNotifications(withIdentifiers: [
          notification.request.identifier
        ])
      }
      var failed = false
      for item in targets where !pending.contains(where: { item.matches($0) }) {
        guard generation == token, !Task.isCancelled else { return }
        do { try await alerts.schedule(id: item.id, version: item.version, date: item.date) } catch
        { failed = true }
      }
      let actual = await alerts.center.pendingNotificationRequests()
      let missed = future.filter { item in !actual.contains(where: item.matches) }.count
      guard generation == token else { return }
      let stale = actual.contains { request in !targets.contains { $0.matches(request) } }
      let status: String
      if stale || failed {
        status = "Check reminders again"
      } else if replica {
        status = allowed ? "Allowed" : "Alerts off"
      } else if !allowed {
        status = auth == .denied ? "Blocked in Settings" : "Alerts off"
      } else if missed > 0 {
        status = "\(missed) unscheduled"
      } else {
        status = "\(targets.count) scheduled"
      }
      event("alerts:" + status)
    }
  }
}

extension Occurrence {
  func matches(_ request: UNNotificationRequest) -> Bool {
    request.identifier == id && AlertRoute(request)?.version == version
  }
}

final class CameraController: UIViewController {
  var stop: (() -> Void)?
  private let preview = AVCaptureVideoPreviewLayer()
  override func viewDidLoad() {
    super.viewDidLoad()
    isModalInPresentation = true
    view.backgroundColor = .black
    preview.videoGravity = .resizeAspectFill
    view.layer.addSublayer(preview)
    let cancel = UIButton(
      configuration: .filled(),
      primaryAction: UIAction(title: "Cancel") { [weak self] _ in self?.stop?() })
    cancel.frame = CGRect(x: 20, y: 30, width: 110, height: 46)
    view.addSubview(cancel)
  }
  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    preview.frame = view.bounds
  }
  func show(_ session: AVCaptureSession) { preview.session = session }
}

final class WhenController: UIViewController, UIAdaptivePresentationControllerDelegate {
  var day = false
  var allowsTimeChoice = false
  var initialValue = ""
  var submit: ((String) -> Void)?
  var cancel: (() -> Void)?
  private let picker = UIDatePicker()

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    cancel?()
  }

  private func formatter(timed: Bool) -> DateFormatter {
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.calendar = Calendar(identifier: .gregorian)
    format.dateFormat = timed ? "yyyy-MM-dd HH:mm" : "yyyy-MM-dd"
    return format
  }

  private func select(_ date: Date, timeFrom previous: Date) {
    let calendar = Calendar.current
    let time = calendar.dateComponents([.hour, .minute], from: previous)
    let selection = calendar.date(
      bySettingHour: time.hour ?? 9, minute: time.minute ?? 0, second: 0, of: date)
    picker.setDate(selection ?? date, animated: true)
  }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    picker.datePickerMode = day ? .date : .dateAndTime
    picker.preferredDatePickerStyle = .wheels
    picker.date = day ? Date() : Date().addingTimeInterval(3600)
    if let saved = formatter(timed: true).date(from: initialValue) {
      picker.date = saved
    } else if let date = formatter(timed: false).date(from: initialValue) {
      select(date, timeFrom: picker.date)
    }
    #if NEXT_TESTS
      if initialValue.isEmpty && ProcessInfo.processInfo.arguments.contains("-nearReminder") {
        picker.date = Date().addingTimeInterval(90)
      }
    #endif
    let save = UIButton(
      configuration: .filled(),
      primaryAction: UIAction(title: "Set reminder") { [weak self] _ in
        guard let self else { return }
        let value = formatter(timed: !day).string(from: picker.date)
        dismiss(animated: true) { [submit] in submit?(value) }
      })
    let cancelButton = UIButton(
      configuration: .plain(),
      primaryAction: UIAction(title: "Cancel reminder picker") { [weak self] _ in
        guard let self else { return }
        dismiss(animated: true) { [cancel] in cancel?() }
      })
    let stack = UIStackView()
    let presets = UIStackView()
    presets.spacing = 8
    presets.distribution = .fillEqually
    for (offset, title) in ["Today", "Tomorrow"].enumerated() {
      let button = UIButton(
        configuration: .tinted(),
        primaryAction: UIAction(title: title) { [weak self] _ in
          guard let self,
            let date = Calendar.current.date(byAdding: .day, value: offset, to: Date())
          else { return }
          select(date, timeFrom: picker.date)
        })
      button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
      presets.addArrangedSubview(button)
    }
    stack.addArrangedSubview(presets)
    if allowsTimeChoice {
      let toggle = UISwitch()
      toggle.accessibilityLabel = "Include time"
      toggle.addAction(UIAction { [weak self, weak toggle] _ in
        guard let self, let toggle else { return }
        let selection = picker.date
        day = !toggle.isOn
        picker.datePickerMode = day ? .date : .dateAndTime
        picker.date = selection
      }, for: .valueChanged)
      let label = UILabel()
      label.text = "Include time"
      label.font = .preferredFont(forTextStyle: .body)
      label.adjustsFontForContentSizeCategory = true
      label.numberOfLines = 0
      label.isAccessibilityElement = false
      let row = UIStackView(arrangedSubviews: [label, toggle])
      row.alignment = .center
      row.spacing = 12
      stack.addArrangedSubview(row)
    }
    [picker, save, cancelButton].forEach(stack.addArrangedSubview)
    [save, cancelButton].forEach {
      $0.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    }
    stack.axis = .vertical
    stack.spacing = 8
    let scroll = UIScrollView()
    scroll.translatesAutoresizingMaskIntoConstraints = false
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(scroll)
    scroll.addSubview(stack)
    let guide = view.safeAreaLayoutGuide
    NSLayoutConstraint.activate([
      scroll.topAnchor.constraint(equalTo: guide.topAnchor),
      scroll.bottomAnchor.constraint(equalTo: guide.bottomAnchor),
      scroll.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
      scroll.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
      stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor, constant: 14),
      stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor, constant: -14),
      stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor, constant: 16),
      stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor, constant: -16),
      stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -32),
    ])
    if traitCollection.preferredContentSizeCategory.isAccessibilityCategory {
      sheetPresentationController?.detents = [.large()]
    } else {
      sheetPresentationController?.detents = [.custom { min(465, $0.maximumDetentValue) }]
    }
    sheetPresentationController?.prefersGrabberVisible = true
  }
}

extension NextScene {
  private var alertKey: String { replica ? "next.pushMask" : "next.localAlerts" }
  private var alertMask: Int {
    UserDefaults.standard.object(forKey: alertKey) as? Int ?? (replica ? 0 : 4)
  }
  private var mentionHandle: String { UserDefaults.standard.string(forKey: "next.mention") ?? "" }

  private func toggleAlert(_ bit: Int) {
    if replica && bit == 2 && alertMask & 2 == 0 && mentionHandle.isEmpty {
      editAlertHandle(enable: true)
      return
    }
    let mask = alertMask ^ bit
    UserDefaults.standard.set(mask, forKey: alertKey)
    if replica { UserDefaults.standard.set(true, forKey: "next.pushPending") }
    refreshAlerts(prompt: mask & bit != 0)
  }

  private func editAlertHandle(enable: Bool) {
    let dialog = UIAlertController(title: "My mention handle",
      message: "Notify me when an agent uses this @handle.", preferredStyle: .alert)
    dialog.addTextField { field in
      field.placeholder = "@handle"
      field.text = self.mentionHandle
      field.autocorrectionType = .no
      field.autocapitalizationType = .none
    }
    dialog.addAction(UIAlertAction(title: "Cancel", style: .cancel))
    dialog.addAction(UIAlertAction(title: "Save", style: .default) { [weak dialog] _ in
      let value = (dialog?.textFields?.first?.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      let handle = String(value.dropFirst(value.hasPrefix("@") ? 1 : 0)).lowercased()
      guard !handle.isEmpty, handle.utf8.count <= 128,
        handle.unicodeScalars.allSatisfy({ CharacterSet.alphanumerics.contains($0) || $0 == "_" || $0 == "-" })
      else { self.event("push-status:Use letters, numbers, underscores or hyphens."); return }
      UserDefaults.standard.set(handle, forKey: "next.mention")
      if enable { self.toggleAlert(2) } else { self.refreshAlerts() }
    })
    window?.rootViewController?.present(dialog, animated: true)
  }

  func refreshAlerts(prompt: Bool = false) {
    let defaults = UserDefaults.standard
    #if NEXT_APNS
    if replica, defaults.object(forKey: alertKey) == nil,
       let handle = Bundle.main.object(forInfoDictionaryKey: "NextInitialAlertHandle") as? String,
       !handle.isEmpty, !handle.hasPrefix("$(") {
      defaults.set(handle, forKey: "next.mention")
      defaults.set(7, forKey: alertKey)
    }
    #endif
    event("alert-options:\(alertMask):\(mentionHandle)")
    guard replica else { reconcile(prompt: prompt); return }
    #if NEXT_APNS
    alertRevision += 1
    let revision = alertRevision
    if alertMask == 0 {
      if defaults.bool(forKey: "next.pushPending") { uploadAlerts(Data()) }
      else { event("push-status:Off on this iPhone") }
      return
    }
    defaults.set(true, forKey: "next.pushPending")
    event("push-status:Connecting…")
    Task {
      let alerts = LocalAlerts(center: .current())
      if prompt { _ = try? await alerts.authorize(quiet: false) }
      let status = await alerts.center.notificationSettings().authorizationStatus
      guard revision == alertRevision else { return }
      if status == .authorized || status == .provisional {
        UIApplication.shared.registerForRemoteNotifications()
      } else {
        event("push-status:Allow notifications in iOS Settings.")
      }
    }
    #else
    event("push-status:Requires a push-enabled build.")
    #endif
  }

  func uploadAlerts(_ data: Data) {
    guard replica, ready, let topic = Bundle.main.bundleIdentifier else { return }
    let mask = alertMask
    guard mask == 0 || !data.isEmpty else { return }
    let registration: [String: Any] = [
      "token": data.map { String(format: "%02x", $0) }.joined(),
      "topic": topic,
      "preferences": ["mask": mask, "handle": mentionHandle] as [String: Any]
    ]
    guard let bytes = try? JSONSerialization.data(withJSONObject: registration),
      let payload = String(data: bytes, encoding: .utf8) else { return }
    let previous = alertUpload
    let revision = alertRevision
    let client = self.client
    event("push-status:Saving on main device…")
    alertUpload = Task {
      await previous?.value
      guard revision == alertRevision else { return }
      let result = await Task.detached { try? client.perform("push", ticket: payload) }.value
      guard revision == alertRevision else { return }
      UserDefaults.standard.set(result != 0, forKey: "next.pushPending")
      if result == 0 {
        event(mask == 0 ? "push-status:Off on this iPhone" : "push-status:Saved on main device")
      } else {
        event("push-status:Change pending. Check the main device and sync again.")
      }
    }
  }
}
