#if NEXT_TESTS
import UIKit

/// Samples main-thread display-link callbacks during a simulator benchmark drag.
final class ScrollPerformance: NSObject {
  private var link: CADisplayLink?
  private var previous: CFTimeInterval?
  private var longest: CFTimeInterval = 0
  private var late = 0
  private var intervals = 0
  private var sample = 0

  @objc func drag(_ gesture: UIPanGestureRecognizer) {
    switch gesture.state {
    case .began:
      finish()
      sample += 1
      previous = nil
      longest = 0
      late = 0
      intervals = 0
      let sampler = CADisplayLink(target: self, selector: #selector(frame(_:)))
      sampler.add(to: .main, forMode: .common)
      link = sampler
    case .ended, .cancelled:
      let current = sample
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
        guard self?.sample == current else { return }
        self?.finish()
      }
    default:
      break
    }
  }

  @objc private func frame(_ link: CADisplayLink) {
    let arrival = CACurrentMediaTime()
    if let previous {
      let interval = arrival - previous
      longest = max(longest, interval)
      intervals += 1
      if interval > (link.targetTimestamp - link.timestamp) * 1.5 { late += 1 }
    }
    previous = arrival
  }

  private func finish() {
    guard let link else { return }
    link.invalidate()
    self.link = nil
    let trace = URL.applicationSupportDirectory.appending(path: "scroll-performance-\(sample).tsv")
    let record = "\(intervals)\t\(late)\t\(longest * 1000)\t\(footprint())\n"
    try? Data(record.utf8).write(to: trace, options: .atomic)
  }

  private func footprint() -> UInt64 {
    var info = task_vm_info_data_t()
    let size = MemoryLayout<task_vm_info_data_t>.stride / MemoryLayout<integer_t>.stride
    var count = mach_msg_type_number_t(size)
    let result = withUnsafeMutablePointer(to: &info) { pointer in
      pointer.withMemoryRebound(to: integer_t.self, capacity: size) { buffer in
        task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), buffer, &count)
      }
    }
    return result == KERN_SUCCESS ? info.phys_footprint : 0
  }
}
#endif
