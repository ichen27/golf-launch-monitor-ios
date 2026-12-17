import Foundation
import simd

/// Image-space zone. Placement and drawing use the same 960 × 540 coordinates.
struct PlacementZone: Equatable {
  static let half = 100.0
  let center: Pixel
  init(_ p: Pixel = Pixel(480, 385)) {
    center = Pixel(min(849, max(110, p.x)), min(429, max(130, p.y)))
  }

  func contains(_ p: Pixel) -> Bool {
    abs(p.x - center.x) <= Self.half && abs(p.y - center.y) <= Self.half
  }

  // Use the same grid as the striped overlay when the center falls outside
  // camera range. This point only anchors the preview, never the trigger.
  static let cell = 2 * half / 16
  func sample(row: Int, column: Int) -> Pixel {
    Pixel(center.x - Self.half + (Double(column) + 0.5) * Self.cell,
          center.y - Self.half + (Double(row) + 0.5) * Self.cell)
  }

  func previewPoint(in calibration: Calibration) -> Pixel? {
    if calibration.inRange(center) { return center }
    var nearest: Pixel?
    for row in 0..<16 {
      for column in 0..<16 {
        let point = sample(row: row, column: column)
        if point.distance(center) < (nearest?.distance(center) ?? .infinity),
          calibration.inRange(point) {
          nearest = point
        }
      }
    }
    return nearest
  }

  func candidate(_ points: [Pixel], near previous: Pixel? = nil) -> Pixel? {
    let focus = previous ?? center
    return points.filter(contains).min { $0.distance(focus) < $1.distance(focus) }
  }
}

/// Two consistent scans are needed before sampling a new point for impact.
struct BallAlignment {
  // The live preview and trigger must agree on the age of usable evidence.
  static let freshness = 0.55
  private(set) var candidate: Pixel?
  mutating func update(_ points: [Pixel], in zone: PlacementZone) -> Pixel? {
    let previous = candidate
    candidate = zone.candidate(points, near: previous)
    guard let candidate, let previous, candidate.distance(previous) <= 3 else { return nil }
    return candidate
  }
  static func verified(_ points: [Pixel], at mark: Pixel) -> Bool {
    points.contains { $0.distance(mark) < 6 }
  }
}

extension Calibration {
  func inRange(_ point: Pixel) -> Bool {
    guard focal > 100, up.y > 0.7, abs(simd_length(up) - 1) < 0.01, height > tee + ballRadius else {
      return false
    }
    let line = ray(point)
    let slope = simd_dot(line, up)
    guard slope < -0.005 else { return false }
    let distance = simd_length(line / (-slope) + up) * (height - tee - ballRadius)
    return (0.8...5).contains(distance)
  }

  /// Keep both mat markers fixed. Only legacy aim uses a target relative to the ball.
  func placed(at point: Pixel) -> Calibration? {
    guard let pose = try? solve(), pose.sensitivity <= 2 else { return nil }
    let line = ray(point)
    let slope = simd_dot(line, pose.up)
    guard slope < -0.005 else { return nil }
    let newCenter = line * (-(height - tee - ballRadius) / slope)
    var adjusted = self
    adjusted.ball = point
    if matStart == nil {
      let aim = ray(target)
      let aimed = aim * (-height / simd_dot(aim, pose.up)) + (newCenter - pose.center)
      guard aimed.z > 0 else { return nil }
      adjusted.target = project(aimed)
    }
    guard let checked = try? adjusted.solve(), checked.sensitivity <= 2 else { return nil }
    return adjusted
  }
}

extension Calibration {
  /// Compare two sightings of the same ball directly above the same mat spot.
  /// A single image cannot distinguish extra range from a raised ball.
  func clearance(above mat: Calibration) -> Double? {
    guard height == mat.height, ballRadius == mat.ballRadius, height > ballRadius + 0.08,
      focal > 100, abs(focal - mat.focal) < 0.5, k1 == mat.k1,
      abs(simd_length(up) - 1) < 0.01, simd_distance(up, mat.up) < 0.003,
      mat.up.y > 0.7, mat.inRange(mat.ball)
    else { return nil }
    let vertical = simd_normalize(mat.up)
    let baseRay = mat.ray(mat.ball)
    let base = baseRay * ((ballRadius - height) / simd_dot(baseRay, vertical))
    let direction = simd_normalize(ray(ball))
    // Closest point on the vertical through the reference ball to the new ray.
    let normal = vertical - direction * simd_dot(vertical, direction)
    guard simd_length_squared(normal) > 0.25 else { return nil }
    let lift = -simd_dot(base, normal) / simd_length_squared(normal)
    guard (0.003...0.072).contains(lift),
      project(base + vertical * lift).distance(ball) < 2 else { return nil }
    return min(0.07, (lift * 1000).rounded() / 1000)
  }
}
