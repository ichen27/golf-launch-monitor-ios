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

  func candidate(_ points: [Pixel], near previous: Pixel? = nil) -> Pixel? {
    let focus = previous ?? center
    return points.filter(contains).min { $0.distance(focus) < $1.distance(focus) }
  }
}

/// Two consistent scans are needed before sampling a new point for impact.
struct BallAlignment {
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

  /// Move the origin to this ball and translate the target by the same distance
  /// in world space, so replacing a ball doesn't rotate the intended shot line.
  func placed(at point: Pixel) -> Calibration? {
    guard let pose = try? solve(), pose.sensitivity <= 2 else { return nil }
    let line = ray(point)
    let slope = simd_dot(line, pose.up)
    guard slope < -0.005 else { return nil }
    let newCenter = line * (-(height - tee - ballRadius) / slope)
    let aim = ray(target)
    let aimed = aim * (-height / simd_dot(aim, pose.up)) + (newCenter - pose.center)
    guard aimed.z > 0 else { return nil }
    var adjusted = self
    adjusted.ball = point
    adjusted.target = project(aimed)
    guard let checked = try? adjusted.solve(), checked.sensitivity <= 2 else { return nil }
    return adjusted
  }
}
