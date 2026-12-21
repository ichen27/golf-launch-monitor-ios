import CoreVideo
import Foundation

enum CaptureSource: String, Codable {
  case departure = "Ball departure"
  case motion = "Tee motion"
  case assisted = "Motion with sound"
  case manual = "Saved last swing"
  case overflow = "Busy · review only"
  case uncertain = "Possible swing · review only"

  var reviewOnly: Bool { self == .manual || self == .overflow || self == .uncertain }
  var countsAsAttempt: Bool { self != .manual && self != .uncertain }
}

/// Retain video when the detector saw a stationary ball but the ordinary
/// trigger did not claim the event. Never extend the calibrated hitting zone.
struct TrailReview {
  private var previous: (point: Pixel, time: Double)?
  private var stable: (point: Pixel, time: Double)?
  private var pending: (time: Double, point: Pixel, emptyScans: Int)?
  private var lastClip = -Double.infinity
  private var lastScan = -Double.infinity

  mutating func scan(_ points: [Pixel], in zone: PlacementZone, at time: Double) {
    guard time.isFinite, time > lastScan else { return }
    lastScan = time
    // Allow one grid cell around the displayed box for video only. If
    // multiple balls could explain the motion, wait for an unambiguous scan.
    let margin = PlacementZone.half + PlacementZone.cell
    let near = points.filter {
      abs($0.x - zone.center.x) <= margin && abs($0.y - zone.center.y) <= margin
    }
    if let event = pending, time > event.time + 0.05 {
      if near.isEmpty && !BallAlignment.verified(points, at: event.point) {
        pending?.emptyScans += 1
      } else {
        pending = nil
      }
    }
    guard near.count == 1, let point = near.first else {
      previous = nil
      if !near.isEmpty { stable = nil }
      return
    }
    if let previous, time - previous.time <= 0.25, point.distance(previous.point) <= 3 {
      stable = (point, time)
    } else {
      stable = nil
    }
    previous = (point, time)
  }

  mutating func motion(at time: Double) {
    guard pending == nil, time - lastClip > 1, let stable,
      (0...0.25).contains(time - stable.time) else { return }
    pending = (time, stable.point, 0)
    self.stable = nil
  }

  mutating func captured(at time: Double) {
    lastClip = time
    pending = nil
    stable = nil
  }

  mutating func take(at time: Double) -> Double? {
    // Allow the normal tracker, delayed pulses and a returning ball to win.
    guard let event = pending, time - event.time >= 0.70 else { return nil }
    pending = nil
    guard event.emptyScans >= 2, time - lastScan < 0.25 else { return nil }
    lastClip = event.time
    return event.time
  }
}

// Use the last confirmed placement even if a club briefly hides the ball.
// A peak proposes a video window. It never supplies a launch measurement.
struct ImpactPulse {
  private var previous = [UInt32](repeating: 0, count: 30 * 29)
  private var samples: [(time: Double, area: Int)] = []
  private var last: Double?
  private var origin: Pixel?
  private var weakPeak: Double?

  mutating func observe(
    _ image: CVPixelBuffer, at p: Pixel, time: Double, fps: Int,
    sound: Double?
  ) -> (Double, CaptureSource)? {
    guard CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let ptr = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt32.self)
    else { return nil }
    let w = CVPixelBufferGetWidth(image)
    let h = CVPixelBufferGetHeight(image)
    let stride = CVPixelBufferGetBytesPerRow(image) / 4
    let cx = Int((p.x + 0.5) * Double(w) / 960)
    let cy = Int((p.y + 0.5) * Double(h) / 540)
    guard cx >= 29 * w / 960, cx + 29 * w / 960 < w, cy >= 35 * h / 540, cy + 21 * h / 540 < h
    else { return nil }
    var changed = 0
    for row in 0..<29 {
      let start = (cy + (2 * row - 35) * h / 540) * stride + cx
      for col in 0..<30 {
        let pixel = ptr[start + (2 * col - 29) * w / 960]
        let k = row * 30 + col
        let old = previous[k]
        previous[k] = pixel
        if abs(Int(pixel & 255) - Int(old & 255)) > 45
          || abs(Int((pixel >> 8) & 255) - Int((old >> 8) & 255)) > 45
          || abs(Int((pixel >> 16) & 255) - Int((old >> 16) & 255)) > 45
        {
          changed += 4
        }
      }
    }
    defer {
      origin = p
      last = time
    }
    guard origin == p, let last, time > last, time - last < 2.5 / Double(fps) else {
      weakPeak = nil
      samples.removeAll(keepingCapacity: true)
      return nil
    }
    return push(area: changed, time: time, fps: fps, sound: sound)
  }

  mutating func push(area: Int, time: Double, fps: Int, sound: Double?) -> (Double, CaptureSource)?
  {
    // Microphone buffers may arrive after the visual comparison window.
    if let weakPeak, let sound, time - weakPeak < 0.18, abs(sound - weakPeak) <= 0.09 {
      self.weakPeak = nil
      return (weakPeak, .assisted)
    }
    let count = fps >= 200 ? 21 : 11
    let edge = fps >= 200 ? 4 : 2
    samples.append((time, area))
    if samples.count > count { samples.removeFirst(samples.count - count) }
    guard samples.count == count,
      let peak = samples[edge..<(count - edge)].max(by: { $0.area < $1.area }),
      peak.area >= 140
    else { return nil }
    func median(_ slice: ArraySlice<(time: Double, area: Int)>) -> Int {
      let a = slice.map { $0.area }.sorted()
      return (a[edge / 2 - 1] + a[edge / 2]) / 2
    }
    let baseline = max(median(samples.prefix(edge)), median(samples.suffix(edge)))
    guard peak.area >= baseline * 3 else { return nil }
    if peak.area >= 250 { return (peak.time, .motion) }
    if let sound, abs(peak.time - sound) <= 0.09 { return (peak.time, .assisted) }
    weakPeak = peak.time
    return nil
  }
}

struct ImpactCandidate {
  let time: Double
  let placement: Calibration
  let source: CaptureSource
}

struct ImpactRecovery {
  private(set) var anchor: Calibration?
  private var lastConfirmed = -Double.infinity
  private var lastSaved = -Double.infinity
  private var pending: ImpactCandidate?
  private var lastPulse = -Double.infinity
  private var dismissedThrough = -Double.infinity
  private var anchorLifetime = 1.5

  // A slow club passing over a teed ball can hide it long enough to look like a
  // departure. Require a short pulse near contact for regulation drivers only.
  mutating func allowsDeparture(_ departure: Double, club: String, foam: Bool, fps: Int) -> Bool {
    guard club == "Driver", !foam, fps == 240 else { return true }
    guard abs(lastPulse - departure) > 0.09 else { return true }
    // Leave time for a full backswing and return. Only an independent pulse
    // can use the old position, and a new placement always supersedes it.
    anchorLifetime = 2.25
    return false
  }

  mutating func confirm(_ placement: Calibration, at time: Double) {
    anchorLifetime = 1.5
    anchor = placement
    lastConfirmed = time
  }

  mutating func position(at time: Double) -> Calibration? {
    if time - lastConfirmed > anchorLifetime || time < lastConfirmed { anchor = nil }
    return anchor
  }

  // Reject both queued peaks and late peaks still inside the sliding
  // window. An obstruction also invalidates the old backup position.
  mutating func dismissMotion(through time: Double, forgetAnchor: Bool = false) {
    dismissedThrough = max(dismissedThrough, time)
    if let pending, pending.time <= dismissedThrough { self.pending = nil }
    if lastPulse <= dismissedThrough { lastPulse = -.infinity }
    if forgetAnchor { anchor = nil }
  }

  mutating func propose(_ event: ImpactCandidate) {
    guard event.time > dismissedThrough else { return }
    lastPulse = event.time
    guard event.time - lastSaved > 0.30, pending == nil else { return }
    pending = event
  }

  // Merge the two views of a single hit. A departure already in progress
  // gets first choice of the origin and timing if both signals agree.
  mutating func take(at time: Double, primary: ImpactCandidate?, checking: Bool) -> ImpactCandidate?
  {
    if let primary {
      if let candidate = pending, abs(candidate.time - primary.time) < 0.15 {
        pending = nil
      }
      if primary.time - lastSaved > 0.30 {
        lastSaved = primary.time
        // The ball has left. A follow-through at the old tee must not
        // propose another video. A fresh placement can arm normally.
        dismissMotion(through: primary.time + 0.30, forgetAnchor: true)
        return primary
      }
    }
    // Never save an old pulse while the primary is still checking for a
    // return. A delayed departure can need its own full analysis tail.
    guard let candidate = pending, time - candidate.time >= 0.23, !checking else { return nil }
    pending = nil
    guard candidate.time - lastSaved > 0.30 else { return nil }
    lastSaved = candidate.time
    return candidate
  }
}
