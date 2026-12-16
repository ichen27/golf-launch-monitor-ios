import CoreVideo
import Foundation

/// One appearance per placement. A disappearing ball is only a candidate
/// until the club clears. PortraitBuffer keeps recording during this check.
final class FoamTrigger {
  private let zone: PortraitZone
  private var candidate: FoamAppearance?
  private var since = 0.0
  private var lastScan = -Double.infinity
  private var last: Double?
  private var ball: FoamAppearance?
  private var missing: Double?
  private var returns = 0
  private var motion = FoamMotion()
  private var state = PortraitTrigger.State.searching
  private(set) var impactTime: Double?
  var center: Pixel? { ball?.center }

  init(zone: PortraitZone) { self.zone = zone }

  func reset() {
    candidate = nil
    ball = nil
    lastScan = -.infinity
    last = nil
    missing = nil
    returns = 0
    motion = FoamMotion()
    impactTime = nil
    state = .searching
  }

  func observe(_ pixel: CVPixelBuffer, at time: Double) -> PortraitTrigger.State {
    if impactTime != nil || !time.isFinite || last.map({ time <= $0 || time - $0 > 0.10 }) == true {
      reset()
    }
    guard time.isFinite else { return .searching }
    defer { last = time }
    guard let ball else {
      if time - lastScan >= 0.05 {
        lastScan = time
        state = .searching
        if let disk = stableDisk(pixel, at: time) {
          if disk.lowContrast {
            state = .lowContrast
          } else {
            self.ball = disk
            candidate = nil
            state = .armed
          }
        }
      }
      return state
    }

    if ball.matches(pixel, near: ball.center) {
      if missing != nil {
        returns += 1
        if returns < 3 { return .checking }
        missing = nil
        candidate = nil
        motion = FoamMotion()
      }
      return .armed
    }

    returns = 0
    if missing == nil { missing = last ?? time }
    let start = missing ?? time
    let elapsed = time - start
    // Positive motion survives a rebound. A stationary club or a folded
    // mat need not resemble the original background for video to survive.
    if elapsed <= 0.065 && motion.follow(pixel, ball: ball, time: time) {
      impactTime = start
      return .departed
    }
    if elapsed >= 0.16 && time - lastScan >= 0.08 {
      lastScan = time
      if let disk = stableDisk(pixel, at: time), !disk.lowContrast,
        disk.center.distance(ball.center) <= 2 * max(disk.radius, ball.radius)
          || (abs(disk.radius - ball.radius) <= 2 && ball.matches(pixel, near: disk.center))
      {
        // A switched or repositioned ball must earn a new lock.
        reset()
        return .searching
      }
    }
    // In a long waggle even the rim can disappear for almost a second.
    // Backdate the event so the 16-frame fit is still centered at contact.
    if elapsed >= 1.08 {
      impactTime = start
      return .departed
    }
    return .checking
  }

  private func stableDisk(_ pixel: CVPixelBuffer, at time: Double) -> FoamAppearance? {
    guard let disk = FoamAppearance.find(pixel, in: zone) else {
      candidate = nil
      return nil
    }
    guard let candidate, candidate.center.distance(disk.center) <= 2.5,
      abs(candidate.radius - disk.radius) <= 2, candidate.lowContrast == disk.lowContrast,
      candidate.matches(pixel, near: disk.center)
    else {
      self.candidate = disk
      since = time
      return nil
    }
    return time - since >= 0.16 ? disk : nil
  }
}

/// Fast path for a compact patch traveling away from address. This only
/// requests a clip. The independent trajectory and club fits authorize play.
private struct FoamMotion {
  private var previous: (point: Pixel, time: Double)?
  private var steps = 0

  mutating func follow(_ image: CVPixelBuffer, ball: FoamAppearance, time: Double) -> Bool {
    guard CVPixelBufferGetWidth(image) == 1920, CVPixelBufferGetHeight(image) == 1080,
      CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
    else { return false }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self)
    else { return false }
    let row = CVPixelBufferGetBytesPerRow(image)
    let x = Int(ball.center.x)
    let y = Int(ball.center.y)
    let step = max(2, Int(ball.radius / 2))
    let limit = Int(2 * ball.radius) + 2
    var hits = 0
    var totalX = 0
    var totalY = 0
    var left = 960
    var right = 0
    var top = 540
    var bottom = 0
    // In the native sensor image the top of the upright preview is x=0.
    for u in stride(from: max(0, x - 96), through: x - Int(ball.radius) - 2, by: step) {
      for v in stride(from: max(0, y - 72), through: min(539, y + 72), by: step) {
        let p = (2 * v + 1) * row + (2 * u + 1) * 4
        guard ball.matchesColor(SIMD3(Int(bytes[p + 2]), Int(bytes[p + 1]), Int(bytes[p]))) else {
          continue
        }
        left = min(left, u)
        right = max(right, u)
        top = min(top, v)
        bottom = max(bottom, v)
        if right - left > limit || bottom - top > limit { return false }
        hits += 1
        totalX += u
        totalY += v
      }
    }
    guard hits >= 4 else { return false }
    let point = Pixel(Double(totalX) / Double(hits), Double(totalY) / Double(hits))
    defer { previous = (point, time) }
    guard let previous, time - previous.time < 0.014,
      previous.point.x - point.x > 1,
      point.distance(ball.center) - previous.point.distance(ball.center) > 2
    else {
      steps = 0
      return false
    }
    steps += 1
    return steps >= 2 && point.distance(ball.center) > 3 * ball.radius
  }
}
