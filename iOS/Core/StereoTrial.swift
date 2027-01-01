import Foundation
import simd

/// Presentation-time evidence measured on the same output that feeds the writer.
struct StereoCadence: Codable {
  private(set) var first: Double?
  private(set) var last: Double?
  private(set) var frames = 0
  private(set) var largestGap = 0.0
  private(set) var invalid = false

  mutating func append(_ seconds: Double) {
    guard seconds.isFinite, last.map({ seconds > $0 }) ?? true else {
      invalid = true
      return
    }
    if let last { largestGap = max(largestGap, seconds - last) }
    if first == nil { first = seconds }
    last = seconds
    frames += 1
  }

  var duration: Double { (last ?? 0) - (first ?? 0) }
  var fps: Double { duration > 0 ? Double(frames - 1) / duration : 0 }
  var sustained240: Bool {
    !invalid && duration >= 0.5 && (235...245).contains(fps) && largestGap < 0.009
  }
}

/// Allow one additional, independent window for startup drops. Never splice
/// good intervals together or discard non-monotonic timestamps.
struct StereoHandoffTiming {
  private(set) var cadence = StereoCadence()
  private(set) var startup: StereoCadence?

  mutating func ready(at seconds: Double, rate: Int) -> Bool {
    cadence.append(seconds)
    guard cadence.duration >= 0.55 else { return false }
    if rate == 240, !cadence.sustained240, !cadence.invalid, startup == nil {
      startup = cadence
      cadence = StereoCadence()
      return false
    }
    return true
  }
}

/// No camera images in either the clip metadata or the diagnostic report.
struct StereoTrial: Codable {
  struct Lens: Codable {
    let width, height: Int
    let fx, fy, cx, cy, pts: Double
    init(_ frame: StereoFrame) {
      width = frame.width
      height = frame.height
      fx = frame.fx
      fy = frame.fy
      cx = frame.cx
      cy = frame.cy
      pts = frame.pts
    }
  }

  struct Pair: Codable {
    let main, ultra: Lens
    let rotationColumns: [SIMD3<Double>]
    let translationMeters, up: SIMD3<Double>
    init(_ p: StereoPair) {
      main = Lens(p.main)
      ultra = Lens(p.ultra)
      rotationColumns = [p.rotation[0], p.rotation[1], p.rotation[2]]
      translationMeters = p.translation
      up = p.up
    }
  }

  /// A real AR surface is an alternative to paired frames, never a synthetic
  /// stereo pair. Persist the source lens so the crop can be audited later.
  struct ARMeasurement: Codable {
    let heightMeters: Double
    let up: SIMD3<Double>  // right, down, forward, like Pair.up
    let scanPosition: String
    let reference: Lens?

    /// Express AR in a centered 1080p reference grid. Version 10 estimates
    /// the remaining change in focal length before verifying the view.
    var croppedLens: Lens? {
      guard let f = reference, (960...8192).contains(f.width),
        (540...f.width).contains(f.height), f.height * 16 >= f.width * 9,
        f.pts.isFinite, (0.1...5).contains(f.fx / Double(f.width)),
        (0.1...5).contains(f.fy / Double(f.width)),
        (0..<Double(f.width)).contains(f.cx), (0..<Double(f.height)).contains(f.cy)
      else { return nil }
      let scale = 1920 / Double(f.width)
      let x = (f.cx + 0.5) * scale - 0.5
      let y = (f.cy + 0.5 - Double(f.height) / 2) * scale + 539.5
      return Lens(StereoFrame(width: 1920, height: 1080, luma: [],
        fx: f.fx * scale, fy: f.fy * scale, cx: x, cy: y, pts: f.pts))
    }

    func supports(_ position: StereoCalibration.Position) -> Bool {
      scanPosition == (position == .closeTrail ? "trail" : position.rawValue)
    }
  }

  /// Numeric evidence only. Preserve both input matrices unchanged. A single
  /// scale about the sensor center transfers the AR optical center as well.
  /// Never translate or rotate the view to hide motion of the stand.
  struct ARMapping: Codable {
    let frameTimes: [Double]
    var fitTiles = 0
    var fitMatches = 0
    var scale: Double?
    var frameMatches = [Int]()
    var frameDriftPixels = [Double]()

    static func project(_ crop: Lens, scale: Double, time: Double) -> Lens {
      Lens(StereoFrame(width: 1920, height: 1080, luma: [],
        fx: crop.fx * scale, fy: crop.fy * scale,
        cx: 959.5 + (crop.cx - 959.5) * scale,
        cy: 539.5 + (crop.cy - 539.5) * scale, pts: time))
    }

    func validTimes(_ main: Lens, cadence: StereoCadence) -> Bool {
      guard frameTimes.count == 5, let first = frameTimes.first, first >= (cadence.first ?? .infinity),
        frameTimes.last == main.pts, cadence.last == main.pts,
        (0.10...0.20).contains(main.pts - first) else { return false }
      return zip(frameTimes, frameTimes.dropFirst()).allSatisfy { $1 - $0 >= 0.032 }
    }

    static func minimumMatches(_ count: Int) -> Int { max(5, (count + 2) / 3) }

    func verifiedLens(main: Lens, crop: Lens, measured: Bool,
      cadence: StereoCadence, verification: StereoHandoffResult) -> Lens? {
      let n = verification.matchedTiles
      guard verification.accepted, (measured ? 16...48 : 9...24).contains(n),
        n <= verification.texturedTiles, n * 2 >= verification.texturedTiles,
        validTimes(main, cadence: cadence), frameMatches.count == 5, frameDriftPixels.count == 5,
        frameMatches.allSatisfy({ $0 >= Self.minimumMatches(n) && $0 <= n }),
        frameDriftPixels.allSatisfy({ (0...(measured ? 4.0 : 2.5)).contains($0) })
      else { return nil }
      if measured { return scale == nil ? main : nil }
      guard let scale, fitMatches >= 7,
        fitTiles >= fitMatches, fitTiles <= 24 else { return nil }
      let lens = Self.project(crop, scale: scale, time: main.pts)
      return plausible(lens, main: main) ? lens : nil
    }

    func plausible(_ lens: Lens, main: Lens) -> Bool {
      guard let scale, (0.90...1.10).contains(scale) else { return false }
      return abs(lens.fx / main.fx - 1) <= 0.02 && abs(lens.fy / main.fy - 1) <= 0.02
        && abs(lens.cx - main.cx) <= 19.2 && abs(lens.cy - main.cy) <= 10.8
    }
  }

  /// Store both orientation sources. AR describes the floor. Only the change
  /// in Core Motion relative to the mounted reading tests stand movement.
  /// All vectors here use the same right/down/forward axes as Pair.up.
  struct ARMotion: Codable {
    let baseline: V3
    let baselineTime: Double
    let readings: [V3]
    let times: [Double?]

    static func degrees(_ a: V3, _ b: V3) -> Double {
      let dot = simd_dot(simd_normalize(a), simd_normalize(b))
      return acos(min(1, max(-1, dot))) * 180 / .pi
    }

    var drifts: [Double] { readings.map { Self.degrees(baseline, $0) } }

    /// A repeated callback isn't another independent sensor observation.
    /// Require four agreeing frames, including the final one, backed by at
    /// least three different samples. All five images must still verify.
    func supportedDrift(ar: ARMeasurement, frames: [Double]) -> Double? {
      guard let reference = ar.reference, abs(simd_length(baseline) - 1) < 0.001,
        baselineTime >= 0, abs(baselineTime - reference.pts) <= 0.05,
        Self.degrees(baseline, ar.up) < 2,
        readings.count == 5, times.count == 5, frames.count == 5,
        readings.allSatisfy({ abs(simd_length($0) - 1) < 0.02 })
      else { return nil }
      var last = baselineTime
      for i in times.indices {
        guard let time = times[i], time > baselineTime, time >= last,
          abs(time - frames[i]) <= 0.10,
          time != last || (i > 0 && readings[i] == readings[i - 1]) else { return nil }
        last = time
      }
      let angles = drifts
      guard angles.allSatisfy({ $0 <= 1.25 }), let final = readings.last else { return nil }
      let steady = readings.indices.filter {
        angles[$0] <= 0.75 && Self.degrees(readings[$0], final) <= 0.35
      }
      guard steady.count >= 4, steady.contains(4),
        Set(steady.compactMap { times[$0] }).count >= 3 else { return nil }
      return steady.map { angles[$0] }.max()
    }
  }

  var arMotion: ARMotion?
  var motionReferenceUp: V3? { version == 11 ? arMotion?.baseline : referenceUp }
  var usesARMapping: Bool { isAR && (version == 10 || version == 11) }

  var arMapping: ARMapping?
  var mappedLens: Lens? {
    guard usesARMapping, let highSpeed, let crop = ar?.croppedLens, let cadence,
      let handoff, !invalidated else { return nil }
    return arMapping?.verifiedLens(main: highSpeed, crop: crop, measured: measuredIntrinsics,
      cadence: cadence, verification: handoff)
  }

  /// The lens never changes modes for a ball setup. Each sample is the inferred
  /// vertical drop to the bottom of the same unteed regulation ball. Centers
  /// use the 960 × 540 sensor grid, time is camera PTS, and up is Y-down here.
  typealias FocalSource = LeadOptics.FocalSource

  struct BallSetup: Codable {
    let heights: [Double]
    let centers: [Pixel]
    let times: [Double]
    let up: V3
    var focalSource: FocalSource?
    var leadOptics: LeadOptics?

    var heightMeters: Double? {
      guard heights.count == 6, heights.allSatisfy({ (0.10...2.50).contains($0) }) else { return nil }
      let ordered = heights.sorted()
      return (ordered[2] + ordered[3]) / 2
    }

    var spreadMeters: Double? {
      guard heights.count == 6, let low = heights.min(), let high = heights.max() else { return nil }
      return high - low
    }

    func matches(_ lens: Lens, cadence: StereoCadence, position: StereoCalibration.Position,
      extendedLead: Bool = false) -> Bool {
      guard let spreadMeters, let heightMeters, abs(simd_length(up) - 1) < 0.001 else { return false }
      if extendedLead && (position != .lead || leadOptics != nil) { return false }
      if let k = leadOptics {
        guard position == .lead, k.validForUltraWide, k.focalSource == focalSource,
          lens.fx == 2 * k.fx, lens.fy == 2 * k.fy,
          lens.cx == 2 * k.cx + 0.5, lens.cy == 2 * k.cy + 0.5 else { return false }
      } else {
        guard lens.fx == lens.fy, lens.cx == 959.5, lens.cy == 539.5 else { return false }
      }
      switch position {
      case .behind:
        guard up.x < -0.65, abs(up.y) < 0.25, spreadMeters <= 0.010,
          heights.allSatisfy({ (0.30...1.60).contains($0) }),
          (1310...1400).contains(lens.fx) else { return false }
      case .trail, .lead:
        let angle = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
        let roll = atan2(up.x, -up.y) * 180 / .pi
        let bounds = position == .lead ? 0.4998...2.50 : 0.1005...1.6003
        guard heights.allSatisfy({ bounds.contains($0) }), leadOptics != nil || (1100...1800).contains(lens.fx),
          spreadMeters <= max(0.015, 0.015 * heightMeters), up.z < 0 else { return false }
        if extendedLead {
          guard LeadMount.extended(tilt: angle, roll: roll) else { return false }
        } else if position == .lead {
          let minimum = leadOptics == nil ? 45.0 : 33.0
          guard ((minimum - 0.0001)...75.0001).contains(angle), abs(roll) <= 1.5001 else { return false }
        } else if up.y >= -0.7 || abs(up.x) >= 0.25 { return false }
      case .closeTrail: return false
      }
      guard
        centers.count == 6, times.count == 6, let first = times.first, first >= 0,
        let last = times.last, last == lens.pts, let end = cadence.last, abs(end - last) <= 0.1,
        zip(times, times.dropFirst()).allSatisfy({ (0.03...0.50).contains($1 - $0) })
      else { return false }
      for (i, point) in centers.enumerated() {
        guard (0..<960).contains(point.x), (0..<540).contains(point.y),
          centers.prefix(i).allSatisfy({ point.distance($0) <= 3 }) else { return false }
        if extendedLead {
          guard let diameter = LeadMount.diameter(point: point, up: V3(up.x, -up.y, up.z),
            height: heights[i], focal: lens.fx, areaEquivalent: true),
            LeadMount.framingIssue(point: point, diameter: diameter) == nil else { return false }
        }
      }
      return true
    }
  }

  /// Only Lead Ultra Wide can provide both focal lengths and a noncentral
  /// principal point. Keep its provenance separate from stereo handoff.
  static func ballCalibration(heights: [Double], centers: [Pixel], times: [Double], up: V3,
    focal: Double, cadence: StereoCadence, position: StereoCalibration.Position = .behind,
    focalSource: FocalSource? = nil, leadOptics: LeadOptics? = nil, extendedLead: Bool = false) -> Self? {
    guard let last = times.last, abs(simd_length(up) - 1) < 0.02 else { return nil }
    var trial = Self()
    // v15 stores a verified six-reading 1× Lead setup outside the standard
    // mount. Keep earlier versions on their original acceptance criteria.
    trial.version = extendedLead ? 15 : (leadOptics != nil ? 14 : (position == .behind ? 12 : 13))
    trial.position = position
    trial.recordOnly = false
    trial.configuredFPS = 240
    trial.cadence = cadence
    trial.deliveredFPS = cadence.fps
    trial.highSpeed = Lens(StereoFrame(width: 1920, height: 1080, luma: [], fx: focal,
      fy: leadOptics.map { 2 * $0.fy } ?? focal, cx: leadOptics.map { 2 * $0.cx + 0.5 } ?? 959.5,
      cy: leadOptics.map { 2 * $0.cy + 0.5 } ?? 539.5, pts: last))
    trial.ballSetup = BallSetup(heights: heights, centers: centers, times: times,
      up: simd_normalize(V3(up.x, -up.y, up.z)), focalSource: focalSource, leadOptics: leadOptics)
    trial.gravityDriftDegrees = 0
    return trial.handoffPassed ? trial : nil
  }

  var ballSetup: BallSetup?
  var isBall: Bool { ballSetup != nil }

  func acceptsBallRadius(_ meters: Double) -> Bool {
    !isBall || abs(meters - radius) < 1e-6
  }

  var ar: ARMeasurement?
  var isAR: Bool { ar != nil }
  var sourceName: String { isBall ? "Ball" : isAR ? "AR" : "Stereo" }
  var referenceUp: SIMD3<Double>? { ballSetup?.up ?? ar?.up ?? pairs.last?.up }
  var referenceLens: Lens? { isBall ? highSpeed : isAR ? ar?.croppedLens : pairs.last?.main }

  var version = 8
  // Older reports did not identify the selected view or capture purpose.
  // Gravity alone cannot distinguish Lead from Close Trail.
  var position: StereoCalibration.Position?
  var recordOnly: Bool?
  var id = UUID()
  var date = Date()
  var pairing: StereoPairingStats?
  var pairs: [Pair] = []
  var captureFailure: String?
  var floor: StereoFloorResult?
  var sparseFloor: StereoFloorResult?  // Original sampling grid, for comparison only.
  var stillness: StereoHandoffResult?
  var handoff: StereoHandoffResult?
  var nominalHandoff: StereoHandoffResult?
  var highSpeed: Lens?
  var measuredIntrinsics = false
  var configuredFPS: Int?
  var cadence: StereoCadence?
  var startupCadence: StereoCadence?
  var handoffExposureSeconds: Double?
  var handoffISO: Double?
  var deliveredFPS: Double?
  var gravityDriftDegrees: Double?
  var switchSeconds: Double?
  var highSpeedFailure: String?
  var invalidated = false

  var handoffPassed: Bool {
    guard let gravityDriftDegrees, let highSpeed, !invalidated, captureFailure == nil,
      highSpeedFailure == nil, configuredFPS == 240, let cadence, cadence.sustained240,
      highSpeed.width == 1920, highSpeed.height == 1080,
      (0...0.75).contains(gravityDriftDegrees) else { return false }
    if let ballSetup {
      guard let position, version == 15 || version == (ballSetup.leadOptics != nil ? 14 : (position == .behind ? 12 : 13))
      else { return false }
      return recordOnly == false
        && ar == nil && arMapping == nil && arMotion == nil && pairs.isEmpty && pairing == nil
        && floor == nil && sparseFloor == nil && stillness == nil && handoff == nil
        && nominalHandoff == nil && switchSeconds == nil && !measuredIntrinsics
        && ballSetup.matches(highSpeed, cadence: cadence, position: position, extendedLead: version == 15)
    }
    guard !(12...15).contains(version), handoff?.accepted == true else { return false }
    if let ar {
      guard pairs.isEmpty, floor == nil, ar.croppedLens != nil,
        let elapsed = switchSeconds, (0...12).contains(elapsed),
        abs(simd_length(ar.up) - 1) < 0.001, position.map(ar.supports) ?? true else { return false }
      if version == 11 {
        guard let arMapping, let supported = arMotion?.supportedDrift(ar: ar, frames: arMapping.frameTimes),
          gravityDriftDegrees + 1e-6 >= supported else { return false }
        return mappedLens != nil
      }
      guard arMotion == nil else { return false }
      if version == 10 { return mappedLens != nil }
      return version == 9 && arMapping == nil && (measuredIntrinsics || handoff?.usedReferenceIntrinsics == true)
    }
    return pairs.count >= 3 && stillness?.accepted == true
  }

  var candidateMeters: Double? {
    guard handoffPassed, let up = referenceUp else { return nil }
    if let ballSetup { return ballSetup.heightMeters }
    if let ar { return (0.1...2.5).contains(ar.heightMeters) ? ar.heightMeters : nil }
    guard floor?.accepted == true, let h = floor?.heightMeters,
      (up.x < -0.65 ? 0.30...1.60 : 0.1005...2.50).contains(h) else { return nil }
    return h
  }

  mutating func checkGravity(_ cameraUp: SIMD3<Double>) {
    guard let reference = motionReferenceUp, abs(simd_length(cameraUp) - 1) < 0.05,
      abs(simd_length(reference) - 1) < 0.05 else {
      invalidated = true
      return
    }
    let angle = ARMotion.degrees(reference, cameraUp)
    gravityDriftDegrees = max(angle, gravityDriftDegrees ?? 0)
    if angle > 0.75 { invalidated = true }
  }
}

/// A value copy belongs to one stationary setup. A shot freezes its own copy
/// before asynchronous analysis, including failures and the original setting.
/// Geometry uses unrotated sensor axes (right, up, forward) in meters, unlike
/// the y-down axes used by the factory stereo transform in the raw trial.
struct StereoCalibration: Codable {
  enum Position: String, Codable { case behind, trail, lead, closeTrail }

  struct Address: Codable {
    let pixel960: Pixel
    let teeMeters, radiusMeters: Double
    let centerMeters, groundMeters: V3
    let forward, right: V3?
  }

  private(set) var version = 1
  private(set) var trial: StereoTrial
  let position: Position
  let manualHeightMeters: Double?
  private(set) var invalidationReason: String?
  private(set) var captureUp: V3?
  private(set) var address: Address?

  init(trial: StereoTrial, position: Position, manualHeightMeters: Double?, recordOnly: Bool = false) {
    self.trial = trial
    self.position = position
    self.manualHeightMeters = manualHeightMeters.flatMap { (0.1...2.5).contains($0) ? $0 : nil }
    // Stamp failures too, without relabeling an already attributed measurement.
    guard trial.position == nil || trial.position == position,
      trial.recordOnly == nil || trial.recordOnly == recordOnly else {
      invalidate("The camera position or mode changed. Repeat camera setup.")
      return
    }
    self.trial.position = position
    self.trial.recordOnly = recordOnly
    guard let h = trial.candidateMeters, let up = trial.referenceUp else { return }
    let valid: Bool
    switch position {
    case .behind:
      // Only paired frames rely on the stereo floor grid. AR follows
      // the same upright bounds as MatScanPosition in the scanner.
      if trial.isAR {
        valid = up.x < -0.7 && abs(up.y) < 0.35 && (0.2987...1.6003).contains(h)
      } else {
        valid = up.x < -0.65 && abs(up.y) < 0.25 && (0.30...1.60).contains(h)
      }
    case .trail:
      valid = up.y < -0.7 && (trial.isAR || abs(up.x) < 0.25) && (0.1005...1.6003).contains(h)
    case .lead, .closeTrail:
      if trial.version == 15 {
        // candidateMeters already rechecked this exact mount and all six
        // sphere measurements through BallSetup.matches.
        valid = position == .lead && trial.isBall && !recordOnly
        break
      }
      let tilt = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
      let roll = atan2(up.x, -up.y) * 180 / .pi
      let minimum = trial.ballSetup?.leadOptics == nil ? 45.0 : 33.0
      let tiltOK = position == .lead ? ((minimum - 0.0001)...75.0001).contains(tilt) : abs(tilt - 52.38) <= 3.0001
      if position == .lead && (!tiltOK || abs(roll) > 1.5001) {
        invalidate("For Lead, aim \(Int(minimum))–75° down and level the long edge. Then repeat camera setup.")
        return
      }
      let bounds = position == .lead ? 0.4998...2.50 : 0.1005...1.6003
      valid = abs(roll) <= 1.5001 && tiltOK && bounds.contains(h)
    }
    if !valid || lens == nil { invalidate("Check the selected position and repeat camera setup.") }
  }

  var heightMeters: Double? {
    guard invalidationReason == nil, lens != nil else { return nil }
    return trial.candidateMeters
  }

  /// The 240 fps format often supplies only nominal FOV. Use the measured
  /// Main setup matrix when the verified handoff established a common grid.
  var lens: StereoTrial.Lens? {
    let camera: StereoTrial.Lens?
    if trial.isBall {
      camera = trial.highSpeed
    } else if trial.usesARMapping {
      camera = trial.mappedLens
    } else {
      camera = trial.measuredIntrinsics ? trial.highSpeed :
        (trial.handoff?.usedReferenceIntrinsics == true ? trial.referenceLens : nil)
    }
    guard let camera, camera.width == 1920, camera.height == 1080,
      (100...6000).contains(camera.fx), (100...6000).contains(camera.fy),
      (0..<1920).contains(camera.cx), (0..<1080).contains(camera.cy) else { return nil }
    return camera
  }

  var focalPixels: Double? { heightMeters == nil ? nil : lens?.fx }

  mutating func invalidate(_ reason: String) {
    if invalidationReason == nil { invalidationReason = reason }
    trial.invalidated = true
    address = nil
  }

  mutating func observe(up: V3) {
    guard !trial.invalidated, trial.referenceUp != nil else { return }
    guard abs(simd_length(up) - 1) < 0.025 else {
      invalidate("Motion data unavailable. Repeat camera setup.")
      return
    }
    trial.checkGravity(V3(up.x, -up.y, up.z))
    if trial.invalidated { invalidate("Phone tilted. Repeat camera setup.") }
  }

  func snapshot(up: V3, fps: Int, width: Int, height: Int) -> Self {
    var result = self
    result.address = nil
    result.observe(up: up)
    result.captureUp = abs(simd_length(up) - 1) < 0.025 ? simd_normalize(up) : nil
    if fps != 240 || width != 1920 || height != 1080 {
      result.invalidate("High-speed format changed. Repeat camera setup.")
    }
    return result
  }

  /// Keep the raw motion reading for auditing drift. Once the image check
  /// proves a common optical frame, use the scanned plane for 3D geometry.
  var groundUp: V3? {
    guard let captureUp else { return nil }
    if let setup = trial.ballSetup { return V3(setup.up.x, -setup.up.y, setup.up.z) }
    guard trial.usesARMapping, let ar = trial.ar else { return captureUp }
    return simd_normalize(V3(ar.up.x, -ar.up.y, ar.up.z))
  }

  /// Intersect a detected resting center ray with the plane one radius above
  /// the tee. An airborne observation has no such constraint.
  func withBall(pixel: Pixel, teeMeters: Double, radiusMeters: Double, forward: V3?) -> Self {
    var result = self
    result.address = nil
    guard let h = heightMeters, let lens, let up = groundUp,
      trial.acceptsBallRadius(radiusMeters),
      (-0.5...959.5).contains(pixel.x), (-0.5...539.5).contains(pixel.y),
      (0...0.102).contains(teeMeters), (0.005...0.05).contains(radiusMeters) else { return result }
    let ray = V3((2 * pixel.x + 0.5 - lens.cx) / lens.fx,
      (lens.cy - 2 * pixel.y - 0.5) / lens.fy, 1)
    let down = -simd_dot(ray, up)
    let rise = teeMeters + radiusMeters
    guard down > 0.01, h > rise else { return result }
    let center = ray * ((h - rise) / down)
    guard simd_length(center) <= 12 else { return result }
    let heading = forward.flatMap { axis -> V3? in
      let flat = axis - simd_dot(axis, up) * up
      guard simd_length(flat).isFinite, simd_length(flat) > 1e-6 else { return nil }
      return simd_normalize(flat)
    }
    result.address = Address(pixel960: pixel, teeMeters: teeMeters, radiusMeters: radiusMeters,
      centerMeters: center, groundMeters: center - up * rise, forward: heading,
      right: heading.map { simd_normalize(simd_cross(up, $0)) })
    return result
  }
}
