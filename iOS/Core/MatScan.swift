import Foundation
import simd

/// An AR camera-to-world pose. Reject invalid transforms before using the
/// transpose as the inverse rotation. Units are metres in a gravity-aligned world.
struct MatScanPose {
  let origin: SIMD3<Float>
  let rotation: simd_float3x3

  init?(_ camera: simd_float4x4) {
    let (a, b, c, t) = camera.columns
    func xyz(_ p: SIMD4<Float>) -> SIMD3<Float> { SIMD3(p.x, p.y, p.z) }
    let x = xyz(a)
    let y = xyz(b)
    let z = xyz(c)
    // Inverting a Float camera matrix can leave a few ULPs of error in
    // the affine row. Retain tight bounds on all four entries.
    let epsilon: Float = 1e-5
    guard abs(a.w) <= epsilon, abs(b.w) <= epsilon, abs(c.w) <= epsilon,
      abs(t.w - 1) <= epsilon, simd_length(xyz(t)).isFinite,
      abs(simd_length(x) - 1) < 0.001, abs(simd_length(y) - 1) < 0.001,
      abs(simd_dot(x, y)) < 0.001, simd_distance(simd_cross(x, y), z) < 0.001
    else { return nil }
    origin = xyz(t)
    rotation = simd_float3x3(columns: (x, y, z))
  }

  func sensorVector(_ vector: SIMD3<Float>) -> V3 {
    // Both use the native landscape sensor frame, with +Y up. AR looks
    // down -Z, Dimple down +Z. The clockwise display rotation happens later.
    let local = rotation.transpose * vector
    return V3(Double(local.x), Double(local.y), -Double(local.z))
  }
}

/// Independent of the app's game and recorder types for offline analysis.
enum MatScanPosition: String, CaseIterable {
  case behind, trail, lead

  fileprivate var code: Double {
    switch self {
    case .behind: return 0
    case .trail: return 1
    case .lead: return 2
    }
  }

  /// Degrees down from horizontal. Roll is measured in the upright preview
  /// after applying the Behind display rotation, or in raw landscape otherwise.
  fileprivate func angles(_ up: V3) -> (tilt: Double, roll: Double) {
    let tilt = atan2(-up.z, hypot(up.x, up.y))
    let roll = self == .behind ? atan2(up.y, -up.x) : atan2(up.x, up.y)
    return (tilt * 180 / .pi, roll * 180 / .pi)
  }

  func mountIssue(camera: simd_float4x4, a: SIMD3<Float>, closeTrail: Bool? = nil) -> String? {
    guard let pose = MatScanPose(camera), simd_length(a).isFinite else {
      return "Find the hitting surface again."
    }
    let up = simd_normalize(pose.sensorVector(SIMD3(0, 1, 0)))
    if self == .trail, let closeTrail, up.y > 0 {
      let (tilt, _) = angles(up)
      if closeTrail && abs(tilt - 52.38) > 3 {
        return String(format: "%.1f° down. Aim for 52° down on the close mount.", tilt)
      }
      if !closeTrail && up.y <= 0.7 {
        return String(format: "%.1f° down. Level the long edge and aim below 45°.", tilt)
      }
    }
    return issue(up: up, height: Double(pose.origin.y - a.y))
  }

  fileprivate func issue(up: V3, height: Double) -> String? {
    let (tilt, roll) = angles(up)
    // Allow Float roundoff at physical boundaries. These are plausibility
    // checks only. Each camera retains its existing independent scoring gates.
    let range: ClosedRange<Double>
    switch self {
    case .behind:
      guard up.x < -0.7, abs(up.y) < 0.35 else { return "Hold the phone upright and level." }
      range = 0.2987...1.6003
    case .trail, .lead:
      guard up.y > 0 else { return "Turn the phone sideways with the top edge left." }
      if self == .lead {
        if tilt < 44.9999 { return String(format: "%.1f° down. Tilt down to 45°–75°.", tilt) }
        if tilt > 75.0001 { return String(format: "%.1f° down. Tilt up to 45°–75°.", tilt) }
        range = 0.4998...2.5
      } else {
        // The fixed Close Trail placement shares the Trail position.
        guard up.y > 0.7 || abs(tilt - 52.38) <= 3.0001 else {
          return String(format: "%.1f° down. Aim below 45° or use 52° for Close.", tilt)
        }
        range = 0.1005...1.6003
      }
      if (self == .lead || up.y <= 0.7) && abs(roll) > 1.5001 {
        return String(format: "Roll %+.1f°. Level the long edge to within ±1.5°.", roll)
      }
    }
    guard range.contains(height) else {
      return height < range.lowerBound
        ? "Raise the phone or recheck the surface."
        : "Lower the phone or recheck the surface."
    }
    return nil
  }
}

/// Sample Core Motion during the AR hold so the switch can compare gravity
/// from the same sensor on both sides. Neither images nor AR frames live here.
struct MatScanMotion {
  typealias Reading = (up: V3, time: Double)
  private var samples = [Reading]()

  mutating func observe(gravity: V3, time: Double) {
    guard time.isFinite, time >= 0, abs(simd_length(gravity) - 1) < 0.02 else {
      samples.removeAll()
      return
    }
    if let last = samples.last {
      if time == last.time { return }  // Two AR callbacks can read the same motion sample.
      if time < last.time || time - last.time > 0.1 { samples.removeAll() }
    }
    // Match the Main camera's raw sensor axes (+Y up) before StereoProbe flips Y.
    let up = simd_normalize(V3(gravity.y, -gravity.x, gravity.z))
    samples.append((up, time))
    if samples.count > 16 { samples.removeFirst() }
  }

  func reference(at frameTime: Double) -> Reading? {
    // Both timestamps are seconds since boot. The latest motion reading can
    // postdate the exposure by the camera delivery delay.
    let recent = samples.filter { (-0.15...0.05).contains($0.time - frameTime) }
    guard recent.count >= 3, let first = recent.first, let last = recent.last,
      last.time - first.time >= 0.04,
      let nearest = recent.min(by: { abs($0.time - frameTime) < abs($1.time - frameTime) }),
      abs(nearest.time - frameTime) <= 0.05,
      recent.allSatisfy({ simd_dot($0.up, nearest.up) >= cos(0.35 * Double.pi / 180) })
    else { return nil }
    return nearest
  }
}

/// A single native, unrotated view for the transfer to Main. Copies of a
/// snapshot share the one-use buffer so setup screens cannot retain pixels
/// after the comparison. Only numeric geometry can enter a recording.
struct MatScanImage {
  let width, height: Int
  let luma: [UInt8]
  let intrinsics: simd_float3x3
  let time: Double
  var motionUp: V3? = nil
  var motionTime: Double? = nil

  var alignedMotionUp: V3? {
    guard let motionUp, let motionTime, time >= 0, motionTime >= 0,
      abs(motionTime - time) <= 0.05, abs(simd_length(motionUp) - 1) < 0.001
    else { return nil }
    return motionUp
  }
}

private final class ScanReference: Equatable {
  @MainActor var pending = true
  @MainActor var image: MatScanImage?
  @MainActor init(_ image: MatScanImage) { self.image = image }
  static func == (lhs: ScanReference, rhs: ScanReference) -> Bool { lhs === rhs }
}

struct MatScanSnapshot: Equatable {
  let position: MatScanPosition
  let heightMeters: Double
  private let up: V3
  private let a, b: V3?
  var hasPair: Bool { b != nil }
  var sensorUp: V3 { up }
  private(set) var motionUp: V3?
  private var reference: ScanReference?

  @MainActor var hasReference: Bool { reference?.pending == true }

  @MainActor func withReference(_ image: MatScanImage) -> Self {
    var result = self
    // Motion remains available to the recorder after the one-use image is consumed.
    result.motionUp = image.alignedMotionUp
    let buffer = ScanReference(image)
    result.reference = buffer
    DispatchQueue.main.asyncAfter(deadline: .now() + 12) { [weak buffer] in buffer?.image = nil }
    return result
  }

  @MainActor func takeReference() -> MatScanImage? {
    reference?.pending = false
    defer { reference?.image = nil }
    return reference?.image
  }

  static func validPair(a: SIMD3<Float>, b: SIMD3<Float>) -> Bool {
    abs(a.y - b.y) <= 0.025 && (0.4...12).contains(simd_distance(a, b))
  }

  init?(
    camera: simd_float4x4, a: SIMD3<Float>, b: SIMD3<Float>? = nil,
    position: MatScanPosition = .behind
  ) {
    guard let pose = MatScanPose(camera), simd_length(a).isFinite else { return nil }
    self.position = position
    up = simd_normalize(pose.sensorVector(SIMD3(0, 1, 0)))
    heightMeters = Double(pose.origin.y - (a.y + (b?.y ?? a.y)) / 2)
    guard position.issue(up: up, height: heightMeters) == nil else { return nil }
    if let b {
      guard position == .behind, Self.validPair(a: a, b: b) else { return nil }
      let first = pose.sensorVector(a - pose.origin)
      let second = pose.sensorVector(b - pose.origin)
      guard first.z > 0.01, second.z > 0.01 else { return nil }
      self.a = first
      self.b = second
    } else {
      // A single point supplies plane height. It can move out of frame
      // during mounting, and its horizontal coordinates are not retained.
      self.a = nil
      self.b = nil
    }
  }

  /// Raw Dimple sensor axes. Gravity alone cannot verify yaw or translation.
  func features(up current: V3) -> [String: Double]? {
    let angles = position.angles(up)
    return Self.validatedFeatures(
      [
        "scanVersion": 1, "scanPosition": position.code, "scanHeightM": heightMeters,
        "scanUpX": up.x, "scanUpY": up.y, "scanUpZ": up.z, "scanTiltDeg": angles.tilt,
        "scanRollDeg": angles.roll, "scanHasPair": hasPair ? 1 : 0, "scanGravityErrorDeg": 0,
      ], position: position, up: current)
  }

  /// Recheck the stored scan against the capture frame. Do not replace the
  /// original up vector, or repeated small adjustments can hide large drift.
  static func validatedFeatures(
    _ features: [String: Double]?, position: MatScanPosition,
    up: V3
  ) -> [String: Double]? {
    guard var values = features, values.count == 10,
      values["scanVersion"] == 1, values["scanPosition"] == position.code,
      let flag = values["scanHasPair"], flag == 0 || (flag == 1 && position == .behind),
      let previous = values["scanGravityErrorDeg"], (0..<2).contains(previous),
      let height = values["scanHeightM"], let x = values["scanUpX"],
      let y = values["scanUpY"], let z = values["scanUpZ"],
      let tilt = values["scanTiltDeg"], let roll = values["scanRollDeg"],
      abs(simd_length(up) - 1) < 0.02
    else { return nil }
    let original = V3(x, y, z)
    let current = simd_normalize(up)
    let angles = position.angles(original)
    guard abs(simd_length(original) - 1) < 0.0001,
      abs(tilt - angles.tilt) < 0.0001, abs(roll - angles.roll) < 0.0001,
      position.issue(up: original, height: height) == nil,
      position.issue(up: current, height: height) == nil
    else { return nil }
    let cosine = simd_dot(simd_normalize(original), current)
    let drift = acos(max(-1, min(cosine, 1))) * 180 / .pi
    guard drift < 2 else { return nil }
    values["scanGravityErrorDeg"] = drift
    return values
  }

  /// Reproject in the new format, never by scaling an AR preview tap.
  /// Gravity catches tilt and roll. A pan or shift requires fresh landmarks.
  func projection(focal: Double, up: V3) -> MatScanProjection? {
    guard let a, let b, (100...4000).contains(focal), abs(simd_length(up) - 1) < 0.02 else {
      return nil
    }
    var lens = Calibration.initial
    lens.focal = focal
    let first = lens.project(a)
    let second = lens.project(b)
    guard MatScanProjection.visible(first, second) else { return nil }
    let cosine = simd_dot(self.up, simd_normalize(up))
    return MatScanProjection(
      a: first, b: second,
      tiltErrorDegrees: acos(max(-1, min(cosine, 1))) * 180 / .pi)
  }

  #if targetEnvironment(simulator)
    /// Fixed synthetic landmarks in a 650 px test camera, not a measured scan.
    static let example = MatScanSnapshot(
      camera: simd_float4x4(
        columns: (
          SIMD4(0, -1, 0, 0), SIMD4(1, 0, 0, 0), SIMD4(0, 0, 1, 0), SIMD4(0, 0.9144, 0, 1)
        )),
      a: SIMD3(-0.23379545, 0, -2.8142045), b: SIMD3(0.20574, 0, -6.19125))!

    static func example(position: MatScanPosition) -> MatScanSnapshot {
      let origin = SIMD4<Float>(0, 0.9144, 0, 1)
      let pitch: Float = (position == .behind ? 0 : position == .trail ? 25 : 58) * .pi / 180
      let side = SIMD4<Float>(1, 0, 0, 0)
      let top = SIMD4<Float>(0, cos(pitch), -sin(pitch), 0)
      let back = SIMD4<Float>(0, sin(pitch), cos(pitch), 0)
      let basis = position == .behind ? (-top, side, back, origin) : (side, top, back, origin)
      return MatScanSnapshot(
        camera: simd_float4x4(columns: basis),
        a: SIMD3(0, 0, -2), position: position)!
    }
  #endif
}

struct MatScanProjection: Equatable {
  let a, b: Pixel
  let tiltErrorDegrees: Double
  var moved: Bool { tiltErrorDegrees >= 2 }

  fileprivate static func visible(_ a: Pixel, _ b: Pixel) -> Bool {
    [a, b].allSatisfy { (0..<960).contains($0.x) && (0..<540).contains($0.y) }
      && a.distance(b) >= 20
  }

  /// Absolute discrepancies in 960 × 540 sensor pixels. Never swap marks
  /// to improve the result or use the taps to fit the same projection.
  func residuals(a: Pixel, b: Pixel) -> (a: Double, b: Double)? {
    guard Self.visible(a, b) else { return nil }
    return (a.distance(self.a), b.distance(self.b))
  }
}

/// The caller supplies valid frames only while the same surface is tracked.
/// A pause keeps the selection but invalidates the mounted measurement.
struct MatScanContinuity {
  enum Action { case accept, pause, reset }
  fileprivate static let frameGap = 0.35
  private var lastFrame: Double?
  private var lastValid: Double?
  private var didReset = false

  /// A bad camera sample must invalidate the hold before it reaches the
  /// tracker, without destroying a sweep measured in the same AR session.
  mutating func step(time: Double, camera: simd_float4x4, tracking: Bool, hardLoss: Bool = false)
    -> Action
  {
    step(time: time, valid: tracking && MatScanPose(camera) != nil, hardLoss: hardLoss)
  }

  mutating func step(time: Double, valid: Bool, hardLoss: Bool = false) -> Action {
    let previous = lastFrame
    lastFrame = time.isFinite && time >= 0 ? time : nil
    let reference = lastValid ?? time
    if hardLoss || lastFrame == nil || time < (previous ?? time) || time > reference + 1.5 {
      lastValid = nil
      defer { didReset = true }
      return didReset ? .pause : .reset
    }
    guard valid, time != previous else { return .pause }
    // A good frame after a callback gap starts a new clock. Require one
    // more contiguous frame before using the measurements again.
    lastValid = time
    didReset = false
    return time > reference + Self.frameGap ? .pause : .accept
  }
}

/// Stabilize the orientation of the controls while sweeping a side camera.
/// Ignore ambiguous gravity when looking almost straight down.
struct MatScanRotation {
  private var landscape = false
  private var candidateSince: Double?
  private var lastFrame: Double?

  mutating func sideways(upX: Double, upY: Double, time: Double) -> Bool {
    guard time.isFinite, time >= 0, upX.isFinite, upY.isFinite, hypot(upX, upY) > 0.14 else {
      candidateSince = nil
      return landscape
    }
    if let lastFrame, time < lastFrame || time > lastFrame + MatScanContinuity.frameGap {
      candidateSince = nil
    }
    lastFrame = time
    // Use different boundaries entering and leaving landscape near 45°.
    let change = landscape ? upY < abs(upX) * 0.8 : upY > abs(upX) * 1.2
    if !change {
      candidateSince = nil
    } else if let start = candidateSince {
      if time >= start + 0.2 {
        landscape.toggle()
        candidateSince = nil
      }
    } else {
      candidateSince = time
    }
    return landscape
  }
}

/// Short-lived coaching thresholds, not evidence of absolute accuracy.
/// A qualifying sweep is followed by a steady phone and stable landmarks.
struct MatScanTracker {
  private struct Hold {
    let pose: MatScanPose
    let a: SIMD3<Float>
    let b: SIMD3<Float>?
    let start: Double
    var frames = 1

    func matches(_ next: MatScanPose, _ first: SIMD3<Float>, _ second: SIMD3<Float>?) -> Bool {
      guard simd_distance(pose.origin, next.origin) < 0.012,
        (0..<3).allSatisfy({ simd_distance(pose.rotation[$0], next.rotation[$0]) < 0.009 })
      else { return false }
      if let b, let second {
        return simd_distance(a, first) < 0.012 && simd_distance(b, second) < 0.012
      }
      return b == nil && second == nil && abs(a.y - first.y) < 0.012
    }
  }

  private var previousTime: Double?
  private var activePosition: MatScanPosition?
  private var baseline: (a: SIMD2<Float>, b: SIMD2<Float>)?
  private var hold: Hold?
  private var latest: MatScanSnapshot?
  private(set) var sweepProgress = 0.0
  private(set) var stillProgress = 0.0

  /// Only resume within the same tracking epoch, as checked by MatScanContinuity.
  mutating func pause() {
    previousTime = nil
    hold = nil
    latest = nil
    stillProgress = 0
  }

  /// False discards this tracking epoch, including any previously tapped points.
  @discardableResult
  mutating func observe(
    camera: simd_float4x4, time: Double, normal: Bool, a: SIMD3<Float>?, b: SIMD3<Float>? = nil,
    position: MatScanPosition = .behind
  ) -> Bool {
    guard normal, time.isFinite, time >= 0, let pose = MatScanPose(camera),
      activePosition == nil || activePosition == position,
      previousTime.map({ time > $0 && time <= $0 + MatScanContinuity.frameGap }) ?? true
    else {
      self = Self()
      return false
    }
    previousTime = time
    activePosition = position
    // Grow a baseline between two real camera positions in the horizontal
    // plane. Turning, lifting or accumulating small jitters cannot fill it.
    if sweepProgress < 1 {
      let point = SIMD2(pose.origin.x, pose.origin.z)
      var ends = baseline ?? (a: point, b: point)
      let fromA = simd_distance(point, ends.a)
      let fromB = simd_distance(point, ends.b)
      let span = max(fromA, fromB)
      if span > simd_distance(ends.a, ends.b) {
        if fromA > fromB { ends.b = point } else { ends.a = point }
        sweepProgress = min(1, Double(span) / 0.25)
      }
      baseline = ends
    }

    latest = nil
    stillProgress = 0
    guard sweepProgress == 1, let a,
      let sample = MatScanSnapshot(camera: camera, a: a, b: b, position: position)
    else {
      hold = nil
      return true
    }
    if var current = hold, current.matches(pose, a, b) {
      current.frames += 1
      hold = current
      stillProgress = min(1, (time - current.start) / 0.6, Double(current.frames) / 6)
      if stillProgress == 1 { latest = sample }
    } else {
      hold = Hold(pose: pose, a: a, b: b, start: time)
    }
    return true
  }

  func snapshot(now: Double) -> MatScanSnapshot? {
    guard let previousTime, (0...0.3).contains(now - previousTime) else { return nil }
    return latest
  }
}
