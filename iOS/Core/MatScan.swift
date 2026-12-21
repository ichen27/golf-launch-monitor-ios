import Foundation
import simd

/// An AR camera-to-world pose. Reject invalid transforms before using the
/// transpose as the inverse rotation. Units are metres in a gravity-aligned world.
private struct MatScanPose {
  let origin: SIMD3<Float>
  let rotation: simd_float3x3

  init?(_ camera: simd_float4x4) {
    let (a, b, c, t) = camera.columns
    func xyz(_ p: SIMD4<Float>) -> SIMD3<Float> { SIMD3(p.x, p.y, p.z) }
    let x = xyz(a)
    let y = xyz(b)
    let z = xyz(c)
    guard a.w == 0, b.w == 0, c.w == 0, t.w == 1, simd_length(xyz(t)).isFinite,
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

/// A single mounted reading for comparison only. Deliberately does not
/// retain a world map, AR pixels, a capture calibration or any scoring state.
struct MatScanSnapshot: Equatable {
  let heightMeters: Double
  private let a, b, up: V3

  static func validPair(a: SIMD3<Float>, b: SIMD3<Float>) -> Bool {
    abs(a.y - b.y) <= 0.025 && (0.4...12).contains(simd_distance(a, b))
  }

  init?(camera: simd_float4x4, a: SIMD3<Float>, b: SIMD3<Float>) {
    guard Self.validPair(a: a, b: b), let pose = MatScanPose(camera) else { return nil }
    let height = pose.origin.y - (a.y + b.y) / 2
    let gravityUp = pose.sensorVector(SIMD3(0, 1, 0))
    let first = pose.sensorVector(a - pose.origin)
    let second = pose.sensorVector(b - pose.origin)
    guard (0.1...2.5).contains(height), first.z > 0.01, second.z > 0.01,
      gravityUp.x < -0.7, abs(gravityUp.y) < 0.35
    else { return nil }
    heightMeters = Double(height)
    self.a = first
    self.b = second
    up = simd_normalize(gravityUp)
  }

  /// Reproject in the new format, never by scaling an AR preview tap.
  /// Gravity catches tilt and roll. A pan or shift requires fresh landmarks.
  func projection(focal: Double, up: V3) -> MatScanProjection? {
    guard (100...4000).contains(focal), abs(simd_length(up) - 1) < 0.02 else { return nil }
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

/// Short-lived coaching thresholds, not evidence of absolute accuracy.
/// A qualifying sweep is followed by a steady phone and stable landmarks.
struct MatScanTracker {
  private struct Hold {
    let pose: MatScanPose
    let a, b: SIMD3<Float>
    let start: Double
    var frames = 1

    func matches(_ next: MatScanPose, _ first: SIMD3<Float>, _ second: SIMD3<Float>) -> Bool {
      simd_distance(pose.origin, next.origin) < 0.012
        && simd_distance(a, first) < 0.012 && simd_distance(b, second) < 0.012
        && (0..<3).allSatisfy { simd_distance(pose.rotation[$0], next.rotation[$0]) < 0.009 }
    }
  }

  private var previousTime: Double?
  private var sweepAxis: SIMD3<Float>?
  private var low: Float = .infinity
  private var high: Float = -.infinity
  private var hold: Hold?
  private var latest: MatScanSnapshot?
  private(set) var sweepProgress = 0.0
  private(set) var stillProgress = 0.0

  /// False discards this tracking epoch, including any previously tapped points.
  @discardableResult
  mutating func observe(
    camera: simd_float4x4, time: Double, normal: Bool, a: SIMD3<Float>?, b: SIMD3<Float>?
  ) -> Bool {
    guard normal, time.isFinite, time >= 0, let pose = MatScanPose(camera),
      previousTime.map({ time > $0 && time - $0 <= 0.35 }) ?? true
    else {
      self = Self()
      return false
    }
    previousTime = time
    // In portrait the sensor Y axis points to the golfer's screen right.
    // Freeze this direction so turning in place cannot generate parallax.
    if sweepAxis == nil {
      var right = pose.rotation.columns.1
      right.y = 0
      if simd_length(right) > 0.8 { sweepAxis = simd_normalize(right) }
    }
    if let sweepAxis {
      let offset = simd_dot(sweepAxis, pose.origin)
      low = min(low, offset)
      high = max(high, offset)
      sweepProgress = min(1, Double(high - low) / 0.25)
    }

    latest = nil
    stillProgress = 0
    guard sweepProgress == 1, let a, let b,
      let sample = MatScanSnapshot(camera: camera, a: a, b: b)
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
