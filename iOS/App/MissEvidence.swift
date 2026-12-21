import AVFoundation
import ImageIO

/// A separate record of the hitting zone. Never creates a Shot or changes a turn.
/// Keep 2 seconds of thumbnail samples per JPEG in row-major order.
struct ZoneSheet {
  static let side = 100
  static let columns = 12
  static let capacity = 120
  private static let width = side * columns
  private(set) var times = [Double]()
  private var pixels = [UInt8](repeating: 0, count: capacity * side * side)

  var full: Bool { times.count == Self.capacity }

  // Always sample the whole marked square, even when placement detection fails.
  mutating func append(
    _ image: CVPixelBuffer, centeredAt center: Pixel, time: Double,
    previous: inout [UInt8]
  ) -> Int? {
    guard !full, time.isFinite, previous.count == Self.side * Self.side,
      CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let w = CVPixelBufferGetWidth(image)
    let h = CVPixelBufferGetHeight(image)
    let stride = CVPixelBufferGetBytesPerRow(image)
    let left = Int(center.x) - 100
    let top = Int(center.y) - 100
    guard left >= 0, left + 200 <= 960, top >= 0, top + 200 <= 540 else { return nil }
    let tile =
      (times.count / Self.columns) * Self.side * Self.width
      + (times.count % Self.columns) * Self.side
    var changed = 0
    for y in 0..<Self.side {
      let row = base + ((top + y * 2 + 1) * h / 540) * stride
      for x in 0..<Self.side {
        let p = row + ((left + x * 2 + 1) * w / 960) * 4
        let gray = (Int(p[0]) + 2 * Int(p[1]) + Int(p[2])) / 4
        let k = y * Self.side + x
        if abs(gray - Int(previous[k])) >= 32 { changed += 1 }
        pixels[tile + y * Self.width + x] = UInt8(gray)
        previous[k] = UInt8(gray)
      }
    }
    times.append(time)
    return changed
  }

  func jpeg() throws -> Data {
    let width = Self.width
    let height = ((times.count + Self.columns - 1) / Self.columns) * Self.side
    let bytes = NSMutableData()
    guard height > 0,
      let provider = CGDataProvider(data: Data(pixels.prefix(width * height)) as CFData),
      let image = CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 8,
        bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: [],
        provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent),
      let target = CGImageDestinationCreateWithData(bytes, "public.jpeg" as CFString, 1, nil)
    else { throw Issue("Cannot prepare zone timeline.") }
    CGImageDestinationAddImage(
      target, image, [kCGImageDestinationLossyCompressionQuality: 0.68] as CFDictionary)
    guard CGImageDestinationFinalize(target) else { throw Issue("Cannot encode zone timeline.") }
    return bytes as Data
  }
}

/// A suspected miss is evidence to inspect, not a count of actual strikes.
struct MissWindow {
  struct Signal {
    let time: Double
    let reason: String
  }
  private var pending = [Signal]()
  private var lastCapture = -Double.infinity

  mutating func suspect(_ reason: String, at time: Double) {
    guard time.isFinite, time - lastCapture > 0.30 else { return }
    if let last = pending.last, time - last.time <= 0.30 { return }
    pending.append(Signal(time: time, reason: reason))
  }

  mutating func captured(at time: Double) {
    lastCapture = time
    pending.removeAll { abs($0.time - time) <= 0.30 }
  }

  mutating func take(at time: Double, stopping: Bool = false) -> Signal? {
    // Give the normal recorder time to claim the same event.
    guard let first = pending.first, stopping || time - first.time >= 0.70 else { return nil }
    return pending.removeFirst()
  }
}

/// Ignore sustained movement across the mat. A short burst surrounded by
/// quieter frames is useful for review even without an identified ball.
struct ZonePulse {
  private var samples: [(time: Double, changed: Int)] = []

  mutating func push(_ changed: Int, at time: Double) -> Double? {
    samples.append((time, changed))
    if samples.count > 9 { samples.removeFirst() }
    guard samples.count == 9, let peak = samples[3...5].max(by: { $0.changed < $1.changed }),
      peak.changed >= 50
    else { return nil }
    let before = samples.prefix(3).map(\.changed).sorted()[1]
    let after = samples.suffix(3).map(\.changed).sorted()[1]
    return peak.changed > 3 * max(before, after) ? peak.time : nil
  }
}

/// Owned by a single Camera.Watch and used exclusively on its capture queue.
final class MissEvidence {
  private let log: CaptureLog
  private let store: EvidenceStore
  private let center: Pixel
  private var sheet = ZoneSheet()
  private var previous = [UInt8](repeating: 0, count: ZoneSheet.side * ZoneSheet.side)
  private var lastSample: Double?
  private var pulse = ZonePulse()
  private var baseline = 0.0
  private var lastActivity = -Double.infinity
  private var window = MissWindow()
  private var stopped = false

  init(zone: PlacementZone, log: CaptureLog, store: EvidenceStore = .shared) {
    center = zone.center
    self.log = log
    self.store = store
  }

  @discardableResult func observe(_ image: CVPixelBuffer, at time: Double) -> Double? {
    guard !stopped, time.isFinite else { return nil }
    // A small allowance avoids missing every other sample due to timestamp rounding.
    if let lastSample, time - lastSample < 0.016 { return nil }
    guard let changed = sheet.append(image, centeredAt: center, time: time, previous: &previous)
    else { return nil }
    var motion: Double?
    if let lastSample, time - lastSample < 0.06 {
      // Keep a searchable marker even for slower motion. Reserve full-size
      // video for isolated bursts and tracker failures.
      if changed >= 50, Double(changed) > 3 * baseline, time - lastActivity > 0.30 {
        log.record("zone activity", frame: time, value: Double(changed))
        lastActivity = time
      }
      baseline += 0.18 * (Double(changed) - baseline)
      if let peak = pulse.push(changed, at: time) {
        motion = peak
        window.suspect("zone motion", at: peak)
      }
    } else {
      pulse = ZonePulse()
      baseline = 0
    }
    lastSample = time
    if sheet.full { flushSheet() }
    return motion
  }

  func transition(from old: SwingTrigger.Event, to event: SwingTrigger.Event, at time: Double) {
    if old == .impact && event == .armed { window.suspect("ball returned", at: time) }
    if old == .impact && event == .waiting { window.suspect("impact rejected", at: time) }
    if old == .armed && event == .waiting { window.suspect("lost lock", at: time) }
  }

  func unconfirmedDriver(at time: Double) {
    log.record("driver departure unconfirmed", frame: time)
    window.suspect("driver departure unconfirmed", at: time)
  }

  func captured(at time: Double) { window.captured(at: time) }

  func check(at time: Double, buffer: ImpactBuffer, stopping: Bool = false) {
    guard !stopped else { return }
    if stopping {
      stopped = true
      flushSheet()
    }
    while let signal = window.take(at: time, stopping: stopping) {
      save(signal, buffer: buffer)
    }
  }

  private func save(_ signal: MissWindow.Signal, buffer: ImpactBuffer) {
    log.record("possible miss", frame: signal.time, reason: signal.reason)
    // Do not flush or wait for the live encoder on behalf of diagnostics.
    guard let frames = buffer.evidence(around: signal.time) else {
      log.record("no encoded window", frame: signal.time)
      return
    }
    store.saveClip(frames, signal: signal, log: log)
  }

  private func flushSheet() {
    guard !sheet.times.isEmpty else { return }
    store.saveSheet(sheet, log: log)
    sheet = ZoneSheet()
  }
}
