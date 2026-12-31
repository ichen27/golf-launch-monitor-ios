import CoreGraphics
import Foundation
import simd

enum ScreenHem {
  static func fit(_ frame: CGImage, left: Pixel, right: Pixel) -> (Pixel, Pixel)? {
    guard let context = CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
      bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0),
      let data = context.data else { return nil }
    context.draw(frame, in: CGRect(x: 0, y: 0, width: 960, height: 540))
    let gray = data.assumingMemoryBound(to: UInt8.self)
    return fit(left: left, right: right) { x, y in Double(gray[y * 960 + x]) }
  }

  // Find the onset of the floor in each column and robustly fit the physical seam.
  static func fit(left: Pixel, right: Pixel, level: (Int, Int) -> Double) -> (Pixel, Pixel)? {
    let width = right.x - left.x
    guard width >= 100, left.x >= 0, right.x <= 959,
      (12...525).contains(left.y), (12...525).contains(right.y) else { return nil }
    var points = [Pixel]()
    for x in Int(left.x.rounded(.up))..<Int(right.x.rounded()) {
      let t = (Double(x) - left.x) / width
      let y = Int((left.y + (right.y - left.y) * t).rounded())
      let profile = (-11...13).map { i in
        0.2 * level(x, y + i - 1) + 0.6 * level(x, y + i) + 0.2 * level(x, y + i + 1)
      }
      let floor = profile.suffix(5).reduce(0, +) / 5
      guard let i = profile.firstIndex(where: { $0 < floor + 5 }), i > 0, i < 24 else { continue }
      points.append(Pixel(t, Double(y + i - 11)))
    }
    guard Double(points.count) >= 0.6 * width else { return nil }
    var a = left.y, b = right.y - left.y
    for _ in 0..<12 {
      var w = 0.0, x = 0.0, y = 0.0, xx = 0.0, xy = 0.0
      for p in points {
        let weight = 1 / hypot(0.75, a + b * p.x - p.y)
        w += weight
        x += weight * p.x
        y += weight * p.y
        xx += weight * p.x * p.x
        xy += weight * p.x * p.y
      }
      guard xx * w > x * x else { return nil }
      b = (xy * w - x * y) / (xx * w - x * x)
      a = (y - b * x) / w
    }
    let residual = points.map { abs(a + b * $0.x - $0.y) }.sorted()
    guard residual[residual.count / 2] <= 1.5, abs(a - left.y) <= 10,
      abs(a + b - right.y) <= 10 else { return nil }
    return (Pixel(left.x, a), Pixel(right.x, a + b))
  }
}

/// A darker hitting strip between two lighter surfaces. Search in ground
/// headings. Parallel edges generally have different slopes in the image.
struct MatStrip {
  struct Edge {
    let near, far: Pixel
    let degrees: Double
  }

  let left, right, center: Edge
  let original: Calibration

  func agrees(with fresh: MatStrip) -> Bool {
    // Gravity alone cannot catch a sideways slide or yaw change.
    for (a, b) in [(left, fresh.left), (right, fresh.right)] {
      guard a.near.distance(b.near) <= 5, a.far.distance(b.far) <= 5,
        abs(a.degrees - b.degrees) <= 1 else { return false }
    }
    return true
  }

  static func fit(_ frame: CGImage, calibration: Calibration) -> MatStrip? {
    guard let gray = pixels(frame) else { return nil }
    return fit(calibration) { x, y in Int(gray[y * 960 + x]) }
  }

  // CGImage is always in raw sensor coordinates. Rotate only the samples
  // and the projected heading. All returned marks stay raw.
  static func fitPortrait(_ frame: CGImage, calibration c: Calibration, forward: V3) -> MatStrip? {
    guard c.up.x < -0.7, let gray = pixels(frame) else { return nil }
    return search(c, forward: forward, scan: .behind) { x, y in Int(gray[y * 960 + x]) }
  }

  /// For Lead, rotate only the scan so the tapped direction runs toward
  /// decreasing rows. The camera can face across or even slightly into play.
  static func fitLead(_ frame: CGImage, calibration c: Calibration, forward: V3) -> MatStrip? {
    guard c.up.y > 0.2, c.up.z < 0, let first = c.matStart,
      abs(c.target.x - first.x) >= 90, let gray = pixels(frame) else { return nil }
    let scan: Scan = c.target.x > first.x ? .leadRight : .leadLeft
    guard let strip = search(c, forward: forward, scan: scan, level: { x, y in
      Int(gray[y * 960 + x])
    }) else { return nil }
    let dx = strip.center.far.x - strip.center.near.x
    guard abs(dx) >= 90, abs(strip.center.far.y - strip.center.near.y) <= abs(dx) * 0.6
    else { return nil }
    return strip
  }

  private static func pixels(_ frame: CGImage) -> [UInt8]? {
    guard let context = CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
      bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0),
      let data = context.data else { return nil }
    context.draw(frame, in: CGRect(x: 0, y: 0, width: 960, height: 540))
    return withExtendedLifetime(context) {
      Array(UnsafeBufferPointer(start: data.assumingMemoryBound(to: UInt8.self), count: 960 * 540))
    }
  }

  static func fit(_ c: Calibration, level: (Int, Int) -> Int) -> MatStrip? {
    guard let pose = try? c.solve(), pose.sensitivity <= 2,
      let strip = search(c, forward: pose.forward, scan: .trail, level: level)
    else { return nil }
    var candidate = c
    candidate.matStart = strip.center.near
    candidate.target = strip.center.far
    guard let aligned = try? candidate.solve(), aligned.sensitivity <= 2 else { return nil }
    return strip
  }

  private enum Scan {
    case trail, behind, leadRight, leadLeft

    func upright(_ p: Pixel) -> Pixel {
      switch self {
      case .trail: return p
      case .behind, .leadLeft: return Pixel(539 - p.y, p.x)
      case .leadRight: return Pixel(p.y, 959 - p.x)
      }
    }

    func raw(_ p: Pixel) -> Pixel {
      switch self {
      case .trail: return p
      case .behind, .leadLeft: return Pixel(p.y, 539 - p.x)
      case .leadRight: return Pixel(959 - p.y, p.x)
      }
    }
  }

  private static func search(
    _ c: Calibration, forward: V3, scan: Scan, level: (Int, Int) -> Int
  ) -> MatStrip? {
    guard c.matStart != nil, c.screenEdge != true, c.k1 == 0,
      (0...959).contains(c.ball.x), (0...539).contains(c.ball.y),
      (100...4000).contains(c.focal), abs(simd_length(forward) - 1) < 0.01,
      abs(simd_length(c.up) - 1) < 0.02, abs(simd_dot(c.up, forward)) < 0.001 else { return nil }
    let anchor = scan.upright(c.ball)
    let across = simd_normalize(simd_cross(c.up, forward))
    let width = scan == .trail ? 960 : 540
    let height = scan == .trail ? 540 : 960
    let jump = scan == .trail ? 3 : (scan == .behind ? 2 : 5)
    let half = Double(30 * jump)
    let offset = scan == .trail || scan == .behind ? 25 : 30 * jump
    let top = min(height - 1 - 60 * jump, max(0, Int(anchor.y) - offset))
    let middle = Double(top) + half
    // The broad step tolerates textured turf. A narrower step localizes
    // high-contrast edges that otherwise give several headings the same
    // score. Cap each contribution so a shoe or club cannot dominate.
    var contrast = [Int](repeating: 0, count: 61 * width)
    var sum = [Int](repeating: 0, count: width + 1)
    for row in 0...60 {
      for x in 0..<width {
        let p = scan.raw(Pixel(Double(x), Double(top + jump * row)))
        sum[x + 1] = sum[x] + level(Int(p.x), Int(p.y))
      }
      for x in 10...(width - 10) {
        let change = (sum[x + 10] - sum[x + 2]) - (sum[x - 2] - sum[x - 10])
        let local = (sum[x + 3] - sum[x]) - (sum[x] - sum[x - 3])
        contrast[width * row + x] = max(-240, min(240, change)) + max(-180, min(180, local))
      }
    }
    // Project a direction homogeneously. Its vanishing point is infinite
    // for a perfectly side-on shot. Dividing by axis.z would lose that case.
    let principal = scan.upright(Pixel(479.5, 269.5))
    func projected(_ degrees: Double) -> V3? {
      let axis = forward + across * tan(degrees * .pi / 180)
      let offset = scan.upright(Pixel(479.5 + c.focal * axis.x, 269.5 - c.focal * axis.y))
      let dx = offset.x - principal.x + principal.x * axis.z
      let dy = offset.y - principal.y + (principal.y - middle) * axis.z
      guard dy < -(half + 10) * abs(axis.z), dy < -1 else { return nil }
      return V3(dx, dy, axis.z)
    }
    func edge(_ x: Double, _ slope: Double, _ degrees: Double) -> Edge {
      Edge(near: Pixel(x + slope * half, middle + half),
        far: Pixel(x - slope * half, middle - half), degrees: degrees)
    }
    var left: Edge?, right: Edge?
    var bestLeft = 0, bestRight = 0
    for halfDegrees in -24...24 {
      let degrees = Double(halfDegrees) / 2
      guard let vp = projected(degrees) else { continue }
      for x in stride(from: 12.0, through: Double(width - 12), by: 3.0) {
        let slope = (vp.x - x * vp.z) / vp.y
        guard x - abs(slope) * half >= 10, x + abs(slope) * half <= Double(width - 10) else { continue }
        let offset = x + slope * (anchor.y - middle) - anchor.x
        guard abs(offset) >= 15 else { continue }
        let side = offset > 0 ? 1 : -1
        var score = 0, support = 0
        for row in 0...60 {
          let column = Int((x + slope * Double((row - 30) * jump)).rounded())
          let step = side * contrast[row * width + column]
          score += step
          if step >= 11 * 8 { support += 1 }
        }
        guard support >= 45, score > 61 * 11 * 11 else { continue }
        if side < 0 && score > bestLeft {
          bestLeft = score
          left = edge(x, slope, degrees)
        } else if side > 0 && score > bestRight {
          bestRight = score
          right = edge(x, slope, degrees)
        }
      }
    }
    guard let left, let right, abs(left.degrees - right.degrees) <= 2,
      abs(left.degrees) < 12, abs(right.degrees) < 12,
      right.far.x - left.far.x >= 60, right.near.x - left.near.x >= 60 else { return nil }
    let degrees = (left.degrees + right.degrees) / 2
    guard let vp = projected(degrees) else { return nil }
    let x = (left.near.x + left.far.x + right.near.x + right.far.x) / 4
    let center = edge(x, (vp.x - x * vp.z) / vp.y, degrees)
    func sensor(_ e: Edge) -> Edge {
      Edge(near: scan.raw(e.near), far: scan.raw(e.far), degrees: e.degrees)
    }
    return MatStrip(left: sensor(left), right: sensor(right), center: sensor(center), original: c)
  }
}
