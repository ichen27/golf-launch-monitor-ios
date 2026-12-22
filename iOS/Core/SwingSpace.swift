import Foundation
import simd

/// Unrotated 960 x 540 sensor coordinates. Time is in seconds on the movie
/// or burst clock minus a common event reference, including sensor row time.
struct SwingObservation: Codable {
  let time: Double
  let pixel: Pixel
  let confidence: Double
  let diameter: Double?

  init(time: Double, pixel: Pixel, confidence: Double, diameter: Double? = nil) {
    self.time = time
    self.pixel = pixel
    self.confidence = confidence
    self.diameter = diameter
  }

  var usable: Bool {
    time.isFinite && (-0.5...959.5).contains(pixel.x) && (-0.5...539.5).contains(pixel.y)
      && confidence.isFinite && confidence > 0 && confidence <= 1
      && (diameter.map { $0.isFinite && $0 > 0 && $0 < 540 } ?? true)
  }
}

/// Preserve both the image evidence and its inferred position in camera meters.
struct SwingPoint: Codable {
  let time: Double
  let position: V3
  let pixel: Pixel
  let confidence: Double
}

/// Native camera basis is right, up, optical forward. The origin of the
/// target frame is on the mat under the resting ball, including on a tee.
struct SwingSpace: Codable, Equatable {
  let fx, fy, cx, cy: Double
  let up: V3
  let height: Double
  let origin: V3
  let radius: Double
  let forward: V3?
  let rest: V3

  func ray(_ pixel: Pixel) -> V3 {
    V3((pixel.x - cx) / fx, (cy - pixel.y) / fy, 1)
  }

  func project(_ point: V3) -> Pixel? {
    guard point.z > 0.001, simd_length_squared(point).isFinite else { return nil }
    return Pixel(cx + fx * point.x / point.z, cy - fy * point.y / point.z)
  }

  /// Downrange, golfer's right when facing the target, height above mat.
  /// Without an independent aim line there is no target-relative direction.
  func world(_ point: V3) -> V3? {
    guard let forward else { return nil }
    return coordinates(point, toward: forward)
  }

  func coordinates(_ point: V3, toward heading: V3) -> V3 {
    let d = point - origin
    return V3(simd_dot(d, heading), simd_dot(d, simd_cross(up, heading)), simd_dot(d, up))
  }

  /// Upper bound in degrees for one analysis pixel of placement error per
  /// floor mark, in any direction. A missing start uses the ball's fixed
  /// ground origin. The bound is conditional on camera pose and intrinsics.
  func aimSpread(start: Pixel?, end: Pixel, screenEdge: Bool) -> Double? {
    guard height > 0, height.isFinite, fx > 0, fy > 0,
      fx.isFinite, fy.isFinite, abs(simd_length(up) - 1) < 0.001 else { return nil }
    let normal = simd_normalize(up)
    let rx = V3(1 / fx, 0, 0), ry = V3(0, -1 / fy, 0)
    let sx = simd_dot(normal, rx), sy = simd_dot(normal, ry)
    typealias Mark = (point: V3, dx: V3, dy: V3)
    func mark(_ pixel: Pixel?) -> Mark? {
      guard let pixel else { return (origin, .zero, .zero) }
      let r = ray(pixel)
      let down = -simd_dot(r, normal)
      // The exact change of the ray-plane intersection has a linear
      // numerator. Bound its denominator over the full one-pixel disk.
      let minDown = down - hypot(sx, sy)
      guard minDown > 0.01 else { return nil }
      let q = r * (height / down)
      return (q, (height * rx + q * sx) / minDown, (height * ry + q * sy) / minDown)
    }
    guard let a = mark(start), let b = mark(end) else { return nil }
    let delta = b.point - a.point
    let axis = screenEdge ? simd_cross(delta, normal) : delta
    let span = simd_length(axis)
    guard span > 0, span.isFinite else { return nil }
    let forward = axis / span, right = simd_cross(normal, forward)
    // A transverse screen edge rotates both its axis and perturbations by
    // 90 degrees. Measure the two input components before this rotation.
    func error(along v: V3) -> Double {
      let direction = screenEdge ? simd_cross(normal, v) : v
      func bound(_ m: Mark) -> Double {
        hypot(simd_dot(m.dx, direction), simd_dot(m.dy, direction))
      }
      return bound(a) + bound(b)
    }
    let run = span - error(along: forward)
    guard run > 0 else { return nil }
    return atan2(error(along: right), run) * 180 / .pi
  }

  /// Reject stale or inconsistent snapshots, including sidecars edited after capture.
  static func verified(_ mount: StereoCalibration) -> Self? {
    guard mount.version == 1, let h = mount.heightMeters, let lens = mount.lens,
      mount.trial.position == nil || mount.position == mount.trial.position,
      let sensorUp = mount.captureUp, abs(simd_length(sensorUp) - 1) < 0.001,
      let up = mount.groundUp, abs(simd_length(up) - 1) < 0.001,
      let address = mount.address, let reference = mount.trial.motionReferenceUp,
      simd_dot(V3(sensorUp.x, -sensorUp.y, sensorUp.z), simd_normalize(reference)) >= cos(0.751 * .pi / 180),
      mount.trial.acceptsBallRadius(address.radiusMeters),
      (0.005...0.05).contains(address.radiusMeters), (0...0.102).contains(address.teeMeters),
      simd_length(address.centerMeters) <= 12, address.centerMeters.z > 0,
      abs(simd_dot(address.groundMeters, up) + h) < 0.0001,
      simd_distance(address.centerMeters - address.groundMeters,
        up * (address.radiusMeters + address.teeMeters)) < 0.0001 else { return nil }
    if let forward = address.forward {
      guard abs(simd_length(forward) - 1) < 0.001, abs(simd_dot(up, forward)) < 0.001 else { return nil }
    }
    let space = Self(fx: lens.fx / 2, fy: lens.fy / 2, cx: (lens.cx - 0.5) / 2,
      cy: (lens.cy - 0.5) / 2, up: up, height: h, origin: address.groundMeters,
      radius: address.radiusMeters, forward: address.forward, rest: address.centerMeters)
    guard let p = space.project(space.rest), p.distance(address.pixel960) < 0.001,
      (-0.5...959.5).contains(p.x), (-0.5...539.5).contains(p.y) else { return nil }
    return space
  }
}
