import CoreGraphics
import CoreVideo
import Foundation

/// Camera-queue trigger for the upright trail-arm view. Keep the sensor axes
/// here (960 × 540). Only a saved clip's analysis can validate an outgoing track.
final class PortraitTrigger {
  enum State: Equatable { case searching, lowContrast, armed, checking, departed }

  /// Setup uses a separate trigger on the native camera stream. Never reuse
  /// its lock, departure or timing as evidence for a shot after Start.
  enum Preview: Equatable {
    case searching, lowContrast, found(Pixel)

    var center: Pixel? {
      if case .found(let point) = self { return point }
      return nil
    }
  }

  func preview(_ pixel: CVPixelBuffer, at time: Double) -> Preview {
    let state = observe(pixel, at: time)
    if state == .lowContrast { return .lowContrast }
    // Capture tolerates brief occlusions while a club passes the ball.
    // In setup, hide the cue and acquire any new position from scratch.
    if state == .checking || state == .departed || missingSince != nil || gapCheck != nil {
      reset()
      return .searching
    }
    guard state == .armed, let center else { return .searching }
    return .found(center)
  }

  private(set) var impactTime: Double?
  // On a long obstruction impactTime is the end of a search interval.
  // Capture the uncertainty before the next sensor frame resets the lock.
  private(set) var coverDuration = 0.0
  private(set) var center: Pixel?

  // A brief obstruction keeps the original lock. The recorder can retain
  // its first frame while we distinguish a return, replacement or timeout.
  var checkingDeparture: Bool { missingSince != nil }
  // The pre-gap position is only for retaining video. Never restore it as
  // the new lock or use it to time a departure across missing camera frames.
  private var gapCheck: (point: Pixel, since: Double)?
  var gapBall: Pixel? { gapCheck?.point }
  private(set) var coverExpired = false
  var maximumFrameGap: Double { foam == nil ? 0.060 : 0.100 }

  private static let side = 41
  private static let middle = side * side / 2

  // Depth varies across a square on the mat. Use the two measured chords
  // to choose a ring once per lock. Radius here is on the half-size tile.
  private struct Ring {
    let spokes: [(inside: Int, outside: Int, far: Int)]

    init(_ inner: Int, _ outer: Int) {
      spokes = (0..<8).map { i in
        let angle = Double(i) * .pi / 4
        func offset(_ radius: Int) -> Int {
          Int((cos(angle) * Double(radius)).rounded())
            + Int((sin(angle) * Double(radius)).rounded()) * PortraitTrigger.side
        }
        return (offset(inner), offset(outer), offset(11))
      }
    }
  }

  // The farthest probe must fit the 20 px margin even during a ±9 px search.
  private static let rings = [Ring(2, 5), Ring(3, 6), Ring(4, 7), Ring(5, 10), Ring(6, 11)]
  private static let standardScale = 2
  private var ring = rings[standardScale]

  // Sample both sides of a circular edge in native pixels. Bright print,
  // shoe seams and mat edges can meet the chord test in two axes.
  private static let rims = (0...35).map { diameter in
    (0..<16).map { i in
      let a = Double(i) * .pi / 8
      func offset(_ scale: Double) -> (x: Int, y: Int) {
        let r = Double(diameter) * 0.5 * scale
        return (Int((r * cos(a)).rounded()) * 4, Int((r * sin(a)).rounded()))
      }
      return (inside: offset(0.45), outside: offset(1.34), beyond: offset(1.9))
    }
  }

  private struct Disk {
    let point: Pixel
    let scale: Int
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
  private let foam: FoamTrigger?
  private var image = [UInt8](repeating: 0, count: side * side)
  private var last: Double?
  private var lastScan = -Double.infinity
  private var stableSince: Double?
  private var anchor: Sample?
  private var background = [Int](repeating: 0, count: 8)
  private var priorBackground = [Int](repeating: 0, count: 8)
  private var footprint = SIMD3<Int>.zero
  // Peripheral color separates the exposed mat from a passing sleeve or leg
  // with similar luminance. Keep the reference from before the club crossed.
  private static let surround = [
    (16, 0), (11, 11), (0, 16), (-11, 11),
    (-16, 0), (-11, -11), (0, -16), (11, -11),
  ]
  private var mat = [SIMD3<Int>](repeating: .zero, count: 8)
  private var priorMat = [SIMD3<Int>]()
  private var referenceMat = [SIMD3<Int>]()
  private var lastMatTime = -Double.infinity
  private var missingSince: Double?
  private var cleared = 0
  private var firstClear: Double?
  private var returns = 0
  private var replacement: (point: Pixel, time: Double)?
  private var candidate: Pixel?

  init(ballRaw: Pixel, foam: Bool = false) throws {
    guard (20..<940).contains(ballRaw.x.rounded()), (20..<520).contains(ballRaw.y.rounded()) else {
      throw Issue("Keep the resting ball farther from the edge of the portrait frame.")
    }
    zone = nil
    let u = Int(ballRaw.x.rounded())
    let v = Int(ballRaw.y.rounded())
    x = u
    y = v
    self.foam =
      foam
      ? FoamTrigger(
        zone: PortraitZone(
          minX: max(20, u - 9), maxX: min(939, u + 9), minY: max(20, v - 9), maxY: min(519, v + 9)))
      : nil
  }

  init(zone: PortraitZone, foam: Bool = false) throws {
    guard zone.valid
    else {
      throw Issue("Keep the hitting zone inside the camera frame.")
    }
    self.zone = zone
    self.foam = foam ? FoamTrigger(zone: zone) : nil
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
    foam?.reset()
    impactTime = nil
    coverDuration = 0
    coverExpired = false
    gapCheck = nil
    center = nil
    anchor = nil
    last = nil
    lastScan = -.infinity
    lastMatTime = -.infinity
    stableSince = nil
    cancelDeparture()
    candidate = nil
  }

  private func cancelDeparture() {
    missingSince = nil
    cleared = 0
    returns = 0
    firstClear = nil
    replacement = nil
  }

  private func missingAcrossGap(_ pixel: CVPixelBuffer, at seconds: Double) -> Pixel? {
    guard let last, seconds - last > maximumFrameGap, seconds - last <= 0.35,
      impactTime == nil, missingSince == nil, let center, let anchor, read(pixel),
      measure(anchor.index).brightness < anchor.brightness - 15,
      backgroundVisible(anchor.index), surfaceAtRest(), findBall() == nil
    else { return nil }
    return center
  }

  // Use the regular acquisition scans to veto a return or replacement.
  // A gap can expire a pending review, but can never confirm a shot.
  private func emptyScan(at seconds: Double) {
    guard let gapCheck, seconds - gapCheck.since >= 0.12 else { return }
    self.gapCheck = nil
    coverExpired = true
  }

  func observe(_ pixel: CVPixelBuffer, at seconds: Double) -> State {
    coverExpired = false
    if let foam {
      let state = foam.observe(pixel, at: seconds)
      center = foam.center
      impactTime = foam.impactTime
      return state
    }
    if impactTime != nil || last.map({ seconds <= $0 || seconds - $0 > maximumFrameGap }) == true {
      let missing = missingAcrossGap(pixel, at: seconds)
      reset()
      if let missing { gapCheck = (missing, seconds) }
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
        guard let disk = search(pixel, in: zone) else {
          emptyScan(at: seconds)
          candidate = nil
          anchor = nil
          stableSince = nil
          return .searching
        }
        gapCheck = nil
        let point = disk.point
        ring = Self.rings[disk.scale]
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
      // A specular highlight can resemble a ball for a single frame. Do
      // not let it move the lock or rewrite the last clean mat samples.
      if missingSince != nil {
        returns += 1
        cleared = 0
        replacement = nil
        if returns < 3 { return .armed }
        cancelDeparture()
      }
      if current.ball { rememberBackground(anchor.index, at: seconds) }
      return .armed
    }

    returns = 0
    if missingSince == nil { missingSince = last ?? seconds }
    let start = missingSince ?? seconds
    let elapsed = seconds - start
    // A club can cover only the central disk while every peripheral
    // probe sees turf. Start the empty-spot clock only after it passes.
    let surroundClear = backgroundVisible(anchor.index)
    if current.brightness < anchor.brightness - 15 && surroundClear && surfaceAtRest() {
      if firstClear == nil { firstClear = last ?? seconds }
      if elapsed >= 0.12 { cleared += 1 }
    } else {
      cleared = 0
      firstClear = nil
      replacement = nil
    }
    if elapsed >= 0.12 {
      if cleared >= 4, let firstClear, seconds - firstClear >= 0.030 {
        // A passing club or the departing ball can briefly look round
        // elsewhere in a large zone. Only veto a stable replacement.
        if let replacement, seconds - replacement.time < 0.035 { return .armed }
        if findBall() != nil {
          reset()
          return .searching
        }
        if let zone, let point = search(pixel, in: zone)?.point {
          guard let replacement else {
            replacement = (point, seconds)
            return .armed
          }
          if replacement.point.distance(point) <= 2.5 {
            reset()
            return .searching
          }
        }
        // Keep the previous timing for short passes. For a sustained
        // obstruction, use the transition back to exposed ground as a
        // search hint. Only video analysis can validate an outgoing ball.
        coverDuration = firstClear - start > 0.040 ? firstClear - start : 0
        impactTime = coverDuration > 0 ? firstClear : start
        return .departed
      }
      if elapsed > (surroundClear ? 0.35 : 0.25) {
        reset()
        coverExpired = true
        return .searching
      }
    }
    return .armed
  }

  private func acquire(at time: Double) -> State {
    lastScan = time
    guard let sample = zone == nil ? findBall() : measure(Self.middle), sample.ball else {
      emptyScan(at: time)
      stableSince = nil
      anchor = nil
      return .searching
    }
    gapCheck = nil
    if let anchor, let stableSince,
      abs(sample.index % Self.side - anchor.index % Self.side) <= 2,
      abs(sample.index / Self.side - anchor.index / Self.side) <= 2,
      abs(sample.brightness - anchor.brightness) <= 30
    {
      guard time - stableSince >= 0.16 else { return .searching }
      center = Pixel(
        Double(x - 20 + sample.index % Self.side), Double(y - 20 + sample.index / Self.side))
      self.anchor = sample
      rememberBackground(sample.index, at: time)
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
    for ray in ring.spokes {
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

  private func rememberBackground(_ index: Int, at time: Double) {
    // Keep a lagged snapshot. The frames immediately before the ball
    // disappears often already contain the approaching clubhead.
    guard time - lastMatTime >= 0.12 else { return }
    for (n, ray) in ring.spokes.enumerated() {
      background[n] = lastMatTime.isFinite ? priorBackground[n] : Int(image[index + ray.far])
      priorBackground[n] = Int(image[index + ray.far])
    }
    referenceMat = lastMatTime.isFinite ? priorMat : mat
    priorMat = mat
    lastMatTime = time
  }

  private func surfaceAtRest() -> Bool {
    // Avoid assuming that turf is green, or that a bright tee is absent.
    // Require two independently sampled peripheral colors to agree with
    // the small area under the original ball. A narrow shaft may remain.
    var similar = 0
    for sample in referenceMat {
      let d = sample &- footprint
      if max(abs(d.x), abs(d.y), abs(d.z)) <= 32 { similar += 1 }
    }
    return similar >= 2
  }

  private func backgroundVisible(_ index: Int) -> Bool {
    var matched = 0
    for (n, ray) in ring.spokes.enumerated() {
      if abs(Int(image[index + ray.far]) - background[n]) < 30 { matched += 1 }
    }
    guard matched >= 4 else { return false }
    var clear = 0
    for i in mat.indices {
      let difference = mat[i] &- referenceMat[i]
      if abs(difference.x) < 30 && abs(difference.y) < 30 && abs(difference.z) < 30 { clear += 1 }
    }
    return clear >= 6
  }

  /// At most 20 searches per second while acquiring. Probe a three-pixel
  /// grid, then locate both sides of promising disks on the native raster.
  /// Evaluate the actual center, not a peak clipped to the user's boundary.
  private func search(_ pixel: CVPixelBuffer, in zone: PortraitZone) -> Disk? {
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
      while before <= 23 && light(p - before * step) >= threshold { before += 1 }
      while after <= 23 && light(p + after * step) >= threshold { after += 1 }
      let width = before + after - 1
      guard before <= 23, after <= 23, (10...35).contains(width) else { return nil }
      return (after - before, width)
    }
    // The original center fit and the wider search use different sampling
    // radii but share the same coordinate conversion and bounds checks.
    func chords(_ u: Int, _ v: Int, radius: Int)
      -> (point: Pixel, center: Int, horizontal: Int, vertical: Int, contrast: Int)?
    {
      let p = (2 * v + 1) * row + (2 * u + 1) * 4
      let core = light(p)
      guard core >= 65 else { return nil }
      let rim =
        (light(p - radius * 4) + light(p + radius * 4)
          + light(p - radius * row) + light(p + radius * row)) / 4
      let contrast = core - rim
      guard contrast >= 22 else { return nil }
      let threshold = rim + contrast * 2 / 5
      guard let h = span(p, 4, threshold), let vertical = span(p, row, threshold),
        abs(h.width - vertical.width) <= 6
      else { return nil }
      // Chord midpoints are in native pixel centers. Convert once to the
      // half-size sensor grid used by taps and the local tracker.
      let cx = (Double(u) + Double(h.shift + 1) * 0.25).rounded()
      let cy = (Double(v) + Double(vertical.shift + 1) * 0.25).rounded()
      let point = Pixel(cx, cy)
      guard zone.contains(point) else { return nil }
      let c = (2 * Int(cy) + 1) * row + (2 * Int(cx) + 1) * 4
      return (point, c, h.width, vertical.width, contrast)
    }
    var best: Disk?
    var score = 0
    for v in stride(from: zone.minY - 1, through: zone.maxY + 1, by: 3) {
      for u in stride(from: zone.minX - 1, through: zone.maxX + 1, by: 3) {
        guard let disk = chords(u, v, radius: 21) else { continue }
        // Verify the rim at the measured scale before ranking. A bright
        // corner or stripe in a wider box must not hide a valid ball.
        let diameter = (disk.horizontal + disk.vertical) / 2
        let scale = min(Self.rings.count - 1, max(0, (diameter - 11) / 5))
        let c = disk.center
        var edges = 0
        var strength = 0
        for spoke in Self.rims[diameter] {
          let inside = light(c + spoke.inside.x + spoke.inside.y * row)
          let outside = light(c + spoke.outside.x + spoke.outside.y * row)
          let beyond = light(c + spoke.beyond.x + spoke.beyond.y * row)
          let difference = inside - max(outside, beyond)
          if difference >= 18 {
            edges += 1
            strength += min(120, difference)
          }
        }
        // A replacement can veto a shot after just two scans, so require
        // clearer edges there and on small glints from shoes or clothing.
        // On a bright mat a nearly complete rim can have low contrast.
        let minimumContrast = edges >= 15 ? 22 : 32
        guard edges >= (diameter < 16 || center != nil ? 14 : 12),
          strength >= 16 * minimumContrast
        else {
          continue
        }
        let value =
          strength / 8 + 10 * edges - 3 * abs(disk.horizontal - disk.vertical)
          - 2 * abs(diameter - 22)
        if value > score {
          score = value
          best = Disk(point: disk.point, scale: scale)
        }
      }
    }
    // The flight solver uses the resting center as a geometric reference.
    // At the trained scale preserve the original center measurement locally
    // without letting another object outside this disk win the search.
    guard let best, center == nil, (1...3).contains(best.scale) else { return best }
    var refined = best
    var highest = 0
    let x0 = zone.minX - 1
    let y0 = zone.minY - 1
    let x1 = x0 + 3 * max(0, (Int(best.point.x) - x0 - 6) / 3)
    let y1 = y0 + 3 * max(0, (Int(best.point.y) - y0 - 6) / 3)
    for v in stride(from: y1, through: min(zone.maxY + 1, y1 + 15), by: 3) {
      for u in stride(from: x1, through: min(zone.maxX + 1, x1 + 15), by: 3) {
        guard let disk = chords(u, v, radius: 16),
          (15...29).contains(disk.horizontal), (15...29).contains(disk.vertical),
          disk.point.distance(best.point) <= 3
        else { continue }
        let c = disk.center
        var edges = 0
        for step in [row + 4, row - 4, -row + 4, -row - 4] {
          if light(c + 6 * step) - light(c + 10 * step) >= 18 { edges += 1 }
        }
        let value =
          disk.contrast + 10 * edges - 3 * (abs(disk.horizontal - 22) + abs(disk.vertical - 22))
        if edges >= 3 && value > highest {
          highest = value
          refined = Disk(point: disk.point, scale: best.scale)
        }
      }
    }
    return refined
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
    func color(_ u: Int, _ v: Int) -> SIMD3<Int> {
      let p = (2 * v + 1) * stride + (2 * u + 1) * 4
      return SIMD3(Int(bytes[p]), Int(bytes[p + 1]), Int(bytes[p + 2]))
    }
    for (i, (dx, dy)) in Self.surround.enumerated() {
      mat[i] = color(x + dx, y + dy)
    }
    if let center {
      let u = Int(center.x), v = Int(center.y)
      footprint = (color(u - 2, v - 2) &+ color(u + 2, v - 2)
        &+ color(u - 2, v + 2) &+ color(u + 2, v + 2)) / 4
    }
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
