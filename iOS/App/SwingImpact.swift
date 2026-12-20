import Foundation

/// Contact timing from two tracks in upright 540 × 960 pixels. The review
/// window is a heuristic, not a calibrated confidence interval or score input.
struct SwingImpact: Codable {
  let seconds: Double
  let uncertainty: Double
  let headPixelsPerSecond: Double?
  /// Clockwise from image right towards image down. This is unrelated to target-line yaw.
  let headDirectionDegrees: Double?

  typealias Sample = (time: Double, point: Pixel)
  private static let frame = 1.0 / 240

  /// Use movie PTS. Ball starts at the first moving detection, excluding
  /// the artificial address anchor used for drawing the replay trace.
  static func estimate(
    ball: [Sample], head: [Sample], address: Pixel, ballDiameter d: Double, nominal: Double
  ) -> SwingImpact? {
    func inside(_ p: Pixel) -> Bool { (0..<540).contains(p.x) && (0..<960).contains(p.y) }
    func valid(_ track: [Sample]) -> Bool {
      track.count >= 3 && track.allSatisfy { $0.time.isFinite && $0.time >= 0 && inside($0.point) }
        && zip(track, track.dropFirst()).allSatisfy { $0.time < $1.time }
    }
    guard nominal.isFinite, nominal >= 0, (4...24).contains(d), inside(address),
      valid(ball), valid(head), contiguous(ball[0], ball[1], ball[2])
    else { return nil }

    // Restrict the constant-velocity approximation to two intervals to limit
    // perspective bias. Require the middle detection to support the same line.
    let a = ball[0]
    let b = ball[1]
    let c = ball[2]
    let dx = c.point.x - a.point.x
    let dy = c.point.y - a.point.y
    let span = hypot(dx, dy)
    let fraction = (b.time - a.time) / (c.time - a.time)
    let residual = b.point.distance(Pixel(a.point.x + fraction * dx, a.point.y + fraction * dy))
    guard span >= d, residual <= min(0.45 * d, 0.20 * span),
      a.point.distance(address) < b.point.distance(address),
      b.point.distance(address) < c.point.distance(address)
    else { return nil }
    let ux = dx / span
    let uy = dy / span
    let x = a.point.x - address.x
    let y = a.point.y - address.y
    let along = x * ux + y * uy
    let cross = abs(x * uy - y * ux)
    let velocity = span / (c.time - a.time)
    let rewind = along / velocity
    let time = a.time - rewind
    guard along >= 0.2 * d, cross <= 0.55 * d, rewind <= 2.5 * frame,
      time >= 0, abs(time - nominal) <= 2 * frame
    else { return nil }

    // A head centroid may trail its striking edge. Require visible approach
    // near departure rather than treating a center crossing as the collision.
    let nearby = head.indices.filter {
      abs(head[$0].time - time) <= 1.25 * frame && head[$0].point.distance(address) <= 1.9 * d
    }
    guard let i = nearby.min(by: { abs(head[$0].time - time) < abs(head[$1].time - time) }),
      i >= 2, contiguous(head[i - 2], head[i - 1], head[i])
    else { return nil }
    let early = head[i - 2].point.distance(address)
    let middle = head[i - 1].point.distance(address)
    let late = head[i].point.distance(address)
    guard early - late >= 0.5 * d, middle <= early + 0.15 * d, late <= middle + 0.15 * d,
      head[i - 2].point.distance(head[i - 1].point) <= 4.5 * d,
      head[i - 1].point.distance(head[i].point) <= 4.5 * d
    else { return nil }

    // Allow one frame for exposure/scan ambiguity. Widen the review
    // window for poor localization, slow departures and longer extrapolation.
    let spread = (0.2 * d + cross + residual * (1 + rewind / frame)) / velocity
    guard spread <= 1.5 * frame else { return nil }
    let motion = approach(head, at: time, diameter: d)
    return Self(
      seconds: time, uncertainty: frame + spread,
      headPixelsPerSecond: motion?.speed, headDirectionDegrees: motion?.direction)
  }

  private static func contiguous(_ a: Sample, _ b: Sample, _ c: Sample) -> Bool {
    abs(b.time - a.time - frame) <= 0.1 * frame && abs(c.time - b.time - frame) <= 0.1 * frame
  }

  /// Average 2D velocity across two coherent pre-contact intervals. A tracker
  /// jump or missing frame can spoil this reading even when timing is usable.
  private static func approach(_ head: [Sample], at time: Double, diameter d: Double)
    -> (speed: Double, direction: Double)?
  {
    guard let i = head.lastIndex(where: { $0.time <= time }), i >= 2,
      time - head[i].time <= 1.1 * frame
    else { return nil }
    let a = head[i - 2]
    let b = head[i - 1]
    let c = head[i]
    let first = a.point.distance(b.point)
    let second = b.point.distance(c.point)
    let dx = c.point.x - a.point.x
    let dy = c.point.y - a.point.y
    let travel = hypot(dx, dy)
    guard contiguous(a, b, c), min(first, second) >= 0.15 * d,
      max(first, second) <= min(4.5 * d, 2.5 * min(first, second)),
      travel >= 0.92 * (first + second)
    else { return nil }
    return (travel / (c.time - a.time), atan2(dy, dx) * 180 / .pi)
  }
}
