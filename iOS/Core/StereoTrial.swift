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
    guard let gravityDriftDegrees, let highSpeed else { return false }
    return !invalidated && captureFailure == nil && highSpeedFailure == nil
      && configuredFPS == 240 && cadence?.sustained240 == true
      && highSpeed.width == 1920 && highSpeed.height == 1080
      && gravityDriftDegrees <= 0.75 && pairs.count >= 3
      && stillness?.accepted == true && handoff?.accepted == true
  }

  var candidateMeters: Double? {
    guard handoffPassed, floor?.accepted == true, let h = floor?.heightMeters,
      let up = pairs.last?.up, (up.x < -0.65 ? 0.30...1.60 : 0.1005...2.50).contains(h) else { return nil }
    return h
  }

  mutating func checkGravity(_ cameraUp: SIMD3<Double>) {
    guard let reference = pairs.last?.up, simd_length(cameraUp) > 0.95,
      simd_length(reference) > 0.95 else {
      invalidated = true
      return
    }
    let cosine = simd_dot(simd_normalize(reference), simd_normalize(cameraUp))
    let angle = acos(min(1, max(-1, cosine))) * 180 / .pi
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
      invalidate("The camera position or mode changed. Repeat stereo setup.")
      return
    }
    self.trial.position = position
    self.trial.recordOnly = recordOnly
    guard let h = trial.candidateMeters, let up = trial.pairs.last?.up else { return }
    let valid: Bool
    switch position {
    case .behind:
      valid = up.x < -0.65 && abs(up.y) < 0.25 && (0.30...1.60).contains(h)
    case .trail:
      valid = up.y < -0.7 && abs(up.x) < 0.25 && (0.1005...1.6003).contains(h)
    case .lead, .closeTrail:
      let tilt = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
      let roll = atan2(up.x, -up.y) * 180 / .pi
      let tiltOK = position == .lead ? (44.9999...75.0001).contains(tilt) : abs(tilt - 52.38) <= 3.0001
      if position == .lead && (!tiltOK || abs(roll) > 1.5001) {
        invalidate("For Lead, aim 45–75° down and level the long edge. Then repeat stereo setup.")
        return
      }
      let bounds = position == .lead ? 0.4998...2.50 : 0.1005...1.6003
      valid = abs(roll) <= 1.5001 && tiltOK && bounds.contains(h)
    }
    if !valid || lens == nil { invalidate("Check the selected position and repeat stereo setup.") }
  }

  var heightMeters: Double? {
    guard invalidationReason == nil, lens != nil else { return nil }
    return trial.candidateMeters
  }

  /// The 240 fps format often supplies only nominal FOV. Use the measured
  /// Main setup matrix when the verified handoff established a common grid.
  var lens: StereoTrial.Lens? {
    let camera = trial.measuredIntrinsics ? trial.highSpeed :
      (trial.handoff?.usedReferenceIntrinsics == true ? trial.pairs.last?.main : nil)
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
    guard !trial.invalidated, !trial.pairs.isEmpty else { return }
    guard abs(simd_length(up) - 1) < 0.025 else {
      invalidate("Motion data unavailable. Repeat stereo setup.")
      return
    }
    trial.checkGravity(V3(up.x, -up.y, up.z))
    if trial.invalidated { invalidate("Phone tilted. Repeat stereo setup.") }
  }

  func snapshot(up: V3, fps: Int, width: Int, height: Int) -> Self {
    var result = self
    result.address = nil
    result.observe(up: up)
    result.captureUp = abs(simd_length(up) - 1) < 0.025 ? simd_normalize(up) : nil
    if fps != 240 || width != 1920 || height != 1080 {
      result.invalidate("High-speed format changed. Repeat stereo setup.")
    }
    return result
  }

  /// Intersect a detected resting center ray with the plane one radius above
  /// the tee. An airborne observation has no such constraint.
  func withBall(pixel: Pixel, teeMeters: Double, radiusMeters: Double, forward: V3?) -> Self {
    var result = self
    result.address = nil
    guard let h = heightMeters, let lens, let up = captureUp,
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
