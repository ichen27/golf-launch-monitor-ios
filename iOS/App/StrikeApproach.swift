import Foundation

/// Image-plane cues for the 58° rightward Strike model. The trajectory mixes
/// height, perspective and path. No single feature measures angle of attack,
/// face rotation or vertical contact. Keep aligned with rust/vision/src/strike/approach.rs.
enum StrikeApproach {
  private static func line(_ x: [Double], _ y: [Double]) -> (slope: Double, intercept: Double) {
    let a = x.reduce(0, +) / Double(x.count)
    let b = y.reduce(0, +) / Double(y.count)
    var xx = 0.0
    var xy = 0.0
    for i in x.indices {
      xx += (x[i] - a) * (x[i] - a)
      xy += (x[i] - a) * (y[i] - b)
    }
    let slope = xy / max(1e-15, xx)
    return (slope, b - slope * a)
  }

  static func features(_ head: StrikeClub, rest: StrikeSample) -> [Float] {
    let absent = [Float](repeating: 0, count: 8)
    let pts = head.points
    guard (3...5).contains(pts.count), let last = pts.last,
      (10...84).contains(rest.diameter), rest.x.isFinite, rest.y.isFinite,
      pts.allSatisfy({
        $0.x.isFinite && $0.y.isFinite && $0.time.isFinite && $0.diameter.isFinite
          && $0.diameter > 0
      })
    else { return absent }

    let scale = 0.04267 / rest.diameter
    let x = pts.map { ($0.x - rest.x) * scale + 0.021335 }
    let y = pts.map { ($0.y - rest.y) * scale }
    let width = pts.map { $0.diameter * scale }
    let t = pts.map { $0.time - last.time + ($0.y - last.y) * (0.003 / 540) }
    for i in 1..<pts.count {
      let step = t[i] - t[i - 1]
      guard x[i] > x[i - 1], step > 0.002, step < 0.014 else { return absent }
    }
    let travel = x[pts.count - 1] - x[0]
    let speed = travel / -t[0]
    guard travel >= 0.08, speed > 4, speed < 85 else { return absent }

    // Parameterize the quadratic using chord travel, in metres. Remove the
    // linear component from z² to isolate each second-order coefficient.
    let z = t.map { $0 * speed }
    let square = z.map { $0 * $0 }
    let basis = line(z, square)
    let bend = z.indices.map { square[$0] - (basis.slope * z[$0] + basis.intercept) }
    let ax = line(bend, x).slope
    let ay = line(bend, y).slope
    let span = line(x, width)
    // Subtract a nominal -0.30/m transverse arc (training median) to reduce
    // the sensitivity of extrapolated contact tangent and offset to noise.
    let flat = x.indices.map { y[$0] + 0.30 * x[$0] * x[$0] }
    let edge = line(x, flat)
    let framing = (479.5 - rest.x) * scale
    let values: [Double] = [
      ax / 0.07, (ay + 0.30) / 0.09,
      span.slope / 0.05, (span.intercept - 0.09) / 0.01,
      (framing - 0.40) / 0.08, (speed - 36) / 14,
      edge.slope / 0.12, edge.intercept / 0.025,
    ]
    return values.map { Float(max(-3, min(3, $0))) }
  }
}
