import CoreGraphics
import CoreVideo
import Foundation

/// Camera-queue trigger for the fixed trail-arm station. Keep the sensor axes
/// here (960 × 540). Only a saved clip's analysis can validate an outgoing track.
final class PortraitTrigger {
  enum State: Equatable { case searching, armed, departed }

  private(set) var impactTime: Double?
  private(set) var center: Pixel?

  // The regulation ball is about 11 pixels across at this station. Each
  // spoke crosses its edge, then samples the surrounding mat or background.
  private static let side = 41
  private static let middle = side * side / 2
  private static let spokes: [(inside: Int, outside: Int, far: Int)] = (0..<8).map { i in
    let angle = Double(i) * .pi / 4
    func offset(_ radius: Double) -> Int {
      Int((cos(angle) * radius).rounded()) + Int((sin(angle) * radius).rounded()) * side
    }
    return (offset(4), offset(7), offset(11))
  }

  private struct Sample {
    let index: Int
    let brightness: Int
    let strength: Int
    let edges: Int
    var ball: Bool { brightness >= 65 && edges >= 6 }
  }

  private var x, y: Int
  private let zone: PortraitZone?
  private var image = [UInt8](repeating: 0, count: side * side)
  private var last: Double?
  private var lastScan = -Double.infinity
  private var stableSince: Double?
  private var anchor: Sample?
  private var background = [Int](repeating: 0, count: 8)
  private var missingSince: Double?
  private var cleared = 0
  private var replacement: (point: Pixel, time: Double)?
  private var candidate: Pixel?

  init(ballRaw: Pixel) throws {
    guard (20..<940).contains(ballRaw.x.rounded()), (20..<520).contains(ballRaw.y.rounded()) else {
      throw Issue("Keep the resting ball farther from the edge of the portrait frame.")
    }
    zone = nil
    x = Int(ballRaw.x.rounded())
    y = Int(ballRaw.y.rounded())
  }

  init(zone: PortraitZone) throws {
    guard zone.valid
    else {
      throw Issue("Keep the hitting zone inside the camera frame.")
    }
    self.zone = zone
    x = zone.minX
    y = zone.minY
  }

  /// Snap a displayed tap to a nearby ball in the unrotated camera preview.
  /// Keep this single-frame hint separate from the stable lock used for capture.
  static func snappedBall(in frame: CGImage, near mark: Pixel) -> Pixel? {
    guard frame.width == 1920, frame.height == 1080 else { return nil }
    let raw = Pixel(mark.y * 960 - 0.5, (1 - mark.x) * 540 - 0.5)
    guard let probe = try? PortraitTrigger(ballRaw: raw) else { return nil }
    let radius = side / 2
    let rect = CGRect(
      x: 2 * (probe.x - radius), y: 2 * (probe.y - radius),
      width: side * 2, height: side * 2)
    guard let patch = frame.cropping(to: rect) else { return nil }
    let drawn = probe.image.withUnsafeMutableBytes { bytes -> Bool in
      guard
        let context = CGContext(
          data: bytes.baseAddress, width: side, height: side,
          bitsPerComponent: 8, bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(),
          bitmapInfo: CGImageAlphaInfo.none.rawValue)
      else { return false }
      context.interpolationQuality = .high
      context.draw(patch, in: CGRect(x: 0, y: 0, width: side, height: side))
      return true
    }
    guard drawn, let ball = probe.findBall() else { return nil }
    let x = Double(probe.x - radius + ball.index % side)
    let y = Double(probe.y - radius + ball.index / side)
    return Pixel(1 - (y + 0.5) / 540, (x + 0.5) / 960)
  }

  func reset() {
    impactTime = nil
    center = nil
    anchor = nil
    last = nil
    lastScan = -.infinity
    stableSince = nil
    missingSince = nil
    cleared = 0
    replacement = nil
    candidate = nil
  }

  func observe(_ pixel: CVPixelBuffer, at seconds: Double) -> State {
    if impactTime != nil || last.map({ seconds <= $0 || seconds - $0 > 0.06 }) == true {
      reset()
    }
    guard seconds.isFinite else {
      reset()
      return .searching
    }
    defer { last = seconds }
    // Search at preview cadence. Watch a locked ball on every sensor frame.
    if center == nil {
      if seconds - lastScan < (zone == nil ? 0.03 : 0.05) { return .searching }
      if let zone {
        lastScan = seconds
        guard let point = search(pixel, in: zone) else {
          candidate = nil
          anchor = nil
          stableSince = nil
          return .searching
        }
        // A new position must earn its own stable lock, even if it looks
        // exactly like the previous ball in its local image.
        if candidate.map({ point.distance($0) > 2.5 }) ?? true {
          candidate = point
          anchor = nil
          stableSince = nil
        }
        x = Int(point.x)
        y = Int(point.y)
      }
    }
    guard read(pixel) else {
      reset()
      return .searching
    }
    guard center != nil, let anchor else { return acquire(at: seconds) }

    let current = measure(anchor.index)
    if current.edges >= 4 && current.brightness * 2 > anchor.brightness {
      // A head crossing the ball for a few frames must not consume this take.
      missingSince = nil
      cleared = 0
      replacement = nil
      rememberBackground(anchor.index)
      return .armed
    }

    if missingSince == nil { missingSince = last ?? seconds }
    let elapsed = seconds - (missingSince ?? seconds)
    // Ignore a person covering the whole view, or a ball shifted a few cm.
    // Require several clear frames, not just an empty or dark center.
    if elapsed >= 0.12 {
      if current.brightness < anchor.brightness - 15 && backgroundVisible(anchor.index) {
        cleared += 1
      } else {
        cleared = 0
        replacement = nil
      }
      if cleared >= 4 {
        // A passing club or the departing ball can briefly look round
        // elsewhere in a large zone. Only veto a stable replacement.
        if let replacement, seconds - replacement.time < 0.035 { return .armed }
        if findBall() != nil {
          reset()
          return .searching
        }
        if let zone, let point = search(pixel, in: zone) {
          guard let replacement else {
            replacement = (point, seconds)
            return .armed
          }
          if replacement.point.distance(point) <= 2.5 {
            reset()
            return .searching
          }
        }
        impactTime = missingSince
        return .departed
      }
      if elapsed > 0.25 {
        reset()
        return .searching
      }
    }
    return .armed
  }

  private func acquire(at time: Double) -> State {
    lastScan = time
    guard let sample = zone == nil ? findBall() : measure(Self.middle), sample.ball else {
      stableSince = nil
      anchor = nil
      return .searching
    }
    if let anchor, let stableSince,
      abs(sample.index % Self.side - anchor.index % Self.side) <= 2,
      abs(sample.index / Self.side - anchor.index / Self.side) <= 2,
      abs(sample.brightness - anchor.brightness) <= 30
    {
      guard time - stableSince >= 0.16 else { return .searching }
      center = Pixel(
        Double(x - 20 + sample.index % Self.side), Double(y - 20 + sample.index / Self.side))
      self.anchor = sample
      rememberBackground(sample.index)
      return .armed
    }
    anchor = sample
    stableSince = time
    return .searching
  }

  private func measure(_ index: Int) -> Sample {
    var light = Int(image[index]) * 4
    var edges = 0
    var strength = 0
    for ray in Self.spokes {
      let inner = Int(image[index + ray.inside])
      let difference = inner - Int(image[index + ray.outside])
      light += inner
      if difference >= 18 { edges += 1 }
      strength += min(140, max(0, difference))
    }
    return Sample(index: index, brightness: light / 12, strength: strength, edges: edges)
  }

  private func findBall() -> Sample? {
    var best: Sample?
    var score = 0
    for dy in -9...9 {
      for dx in -9...9 {
        let candidate = measure(Self.middle + dy * Self.side + dx)
        let value = candidate.strength - dx * dx - dy * dy
        if candidate.ball && value > score {
          score = value
          best = candidate
        }
      }
    }
    return best
  }

  private func rememberBackground(_ index: Int) {
    for (n, ray) in Self.spokes.enumerated() { background[n] = Int(image[index + ray.far]) }
  }

  private func backgroundVisible(_ index: Int) -> Bool {
    var matched = 0
    for (n, ray) in Self.spokes.enumerated() {
      if abs(Int(image[index + ray.far]) - background[n]) < 30 { matched += 1 }
    }
    return matched >= 4
  }

  /// At most 20 searches per second while acquiring. Probe a three-pixel
  /// grid, then locate both sides of promising disks on the native raster.
  /// Evaluate the actual center, not a peak clipped to the user's boundary.
  private func search(_ pixel: CVPixelBuffer, in zone: PortraitZone) -> Pixel? {
    guard CVPixelBufferGetWidth(pixel) == 1920, CVPixelBufferGetHeight(pixel) == 1080,
      CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(pixel)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let row = CVPixelBufferGetBytesPerRow(pixel)
    func light(_ p: Int) -> Int {
      (29 * Int(bytes[p]) + 150 * Int(bytes[p + 1]) + 77 * Int(bytes[p + 2])) >> 8
    }
    func span(_ p: Int, _ step: Int, _ threshold: Int) -> (shift: Int, width: Int)? {
      var before = 1
      var after = 1
      while before <= 18 && light(p - before * step) >= threshold { before += 1 }
      while after <= 18 && light(p + after * step) >= threshold { after += 1 }
      let width = before + after - 1
      guard before <= 18, after <= 18, (15...29).contains(width) else { return nil }
      return (after - before, width)
    }
    var best: Pixel?
    var score = 0
    for v in stride(from: zone.minY - 1, through: zone.maxY + 1, by: 3) {
      for u in stride(from: zone.minX - 1, through: zone.maxX + 1, by: 3) {
        let index = (2 * v + 1) * row + (2 * u + 1) * 4
        let core = light(index)
        guard core >= 65 else { continue }
        let rim =
          (light(index - 64) + light(index + 64)
            + light(index - 16 * row) + light(index + 16 * row)) / 4
        let contrast = core - rim
        guard contrast >= 22 else { continue }
        let threshold = rim + contrast * 2 / 5
        guard let horizontal = span(index, 4, threshold),
          let vertical = span(index, row, threshold),
          abs(horizontal.width - vertical.width) <= 6
        else { continue }
        // Each chord midpoint is in native pixel centers. Convert once to
        // the half-size sensor grid used by the taps and the local tracker.
        let cx = (Double(u) + Double(horizontal.shift + 1) * 0.25).rounded()
        let cy = (Double(v) + Double(vertical.shift + 1) * 0.25).rounded()
        let point = Pixel(cx, cy)
        guard zone.contains(point) else { continue }
        // A crossing shaft or bright club edge can pass the two chords.
        // Check the disk in both diagonal directions before accepting it
        // for acquisition or treating it as a repositioned ball.
        let c = (2 * Int(cy) + 1) * row + (2 * Int(cx) + 1) * 4
        var diagonal = 0
        for step in [row + 4, row - 4, -row + 4, -row - 4] {
          if light(c + 6 * step) - light(c + 10 * step) >= 18 { diagonal += 1 }
        }
        guard diagonal >= 3 else { continue }
        let value =
          contrast + 10 * diagonal - 3 * (abs(horizontal.width - 22) + abs(vertical.width - 22))
        if value > score {
          score = value
          best = point
        }
      }
    }
    return best
  }

  // Never retain a camera-owned buffer. Downsample only the local 82 × 82
  // sensor patch into a reusable grayscale tile with the same scale as taps.
  private func read(_ pixel: CVPixelBuffer) -> Bool {
    guard CVPixelBufferGetWidth(pixel) == 1920, CVPixelBufferGetHeight(pixel) == 1080,
      CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return false }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(pixel)?.assumingMemoryBound(to: UInt8.self) else {
      return false
    }
    let stride = CVPixelBufferGetBytesPerRow(pixel)
    func luma(_ i: Int) -> Int {
      29 * Int(bytes[i]) + 150 * Int(bytes[i + 1]) + 77 * Int(bytes[i + 2])
    }
    for j in 0..<Self.side {
      let row = (y - 20 + j) * 2 * stride + (x - 20) * 8
      for i in 0..<Self.side {
        let p = row + i * 8
        let value = luma(p) + luma(p + 4) + luma(p + stride) + luma(p + stride + 4)
        image[j * Self.side + i] = UInt8((value + 512) >> 10)
      }
    }
    return true
  }
}
