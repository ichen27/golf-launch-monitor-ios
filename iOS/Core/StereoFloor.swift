import Accelerate
import Foundation
import simd

/// Diagnostic summary only. No frame, feature coordinate or image patch is persisted.
struct StereoFloorResult: Codable {
  var heightMeters: Double?
  var accepted = false
  var reason: String
  var pairsUsed = 0
  var matches = 0
  var residualPixels: Double?
  var regionSpreadMeters: Double?
  var pairSpreadMeters: Double?
  var fits: [PairFit]?

  /// Diagnostic fits include rejected candidates. Only heightMeters on
  /// an accepted result can supply an estimate to the handoff check.
  struct PairFit: Codable {
    let pairIndex, count: Int
    let height, residual: Double
    let optics: SIMD4<Double>
    let heightLeverage: Double
    // Portrait order in the sampled area: upper right, upper left,
    // lower right, lower left. Each refit omits one entire region.
    let regionCounts: [Int]
    let omittedHeights: [Double]
    let heldOutBiasPixels: [SIMD2<Double>]

    var spread: Double {
      let heights = omittedHeights + [height]
      return heights.max()! - heights.min()!
    }
  }
}

/// Fit a horizontal surface seen from the upright, stationary Behind mount.
/// Gravity supplies a normal, the factory baseline supplies metric scale.
/// Nothing here establishes target direction, mat identity or shot eligibility.
enum StereoFloor {
  private typealias Point = SIMD2<Double>
  private typealias Ray = SIMD3<Double>
  private typealias Optics = SIMD4<Double>

  private struct Match {
    let base, shift: Ray
    let pixel: Point
    let quadrant: Int
    let originalSite: Bool
  }

  private struct Fit {
    var inverseHeight = 1.0
    var heightLeverage = 0.0
    // Relative scale, first radial coefficient, Ultra x/y offsets in pixels.
    var optics = Optics(1, 0, 0, 0)

    func project(_ base: Ray, _ shift: Ray, _ f: Point) -> Point {
      let p = base + shift * inverseHeight
      let v = Point(p.x, p.y) / p.z
      return f * v * (optics.x + optics.y * simd_length_squared(v)) + Point(optics.z, optics.w)
    }
  }

  private typealias Sample = StereoFloorResult.PairFit

  static func estimate(_ pairs: [StereoPair]) -> StereoFloorResult {
    compare(pairs).floor
  }

  /// Reuse matches at the original sites as a paired control. Never pick
  /// a result based on which grid passed or combine the two estimates.
  static func compare(_ pairs: [StereoPair]) -> (floor: StereoFloorResult, sparse: StereoFloorResult?) {
    var failure = StereoFloorResult(reason: "Hold the phone still for fresh paired frames.")
    guard pairs.count >= 2, let first = pairs.first else { return (failure, nil) }
    var previous = Point(repeating: -Double.infinity)
    for pair in pairs {
      let a = pair.main, b = pair.ultra
      guard valid(a), valid(b), valid(pair), abs(a.pts - b.pts) <= 0.025,
        a.pts > previous.x, b.pts > previous.y else { return (failure, nil) }
      previous = Point(a.pts, b.pts)
      guard simd_distance(first.up, pair.up) < 0.012 else {
        failure.reason = "The phone tilted during the check. Steady the stand and retry."
        return (failure, nil)
      }
    }
    // Keep the 11-pixel matching patches separated on the Ultra grid.
    let dense = pairs.allSatisfy {
      Double($0.main.width) * 0.0135 * $0.ultra.fx / $0.main.fx >= 11
        && Double($0.main.height) * 0.032 * $0.ultra.fy / $0.main.fy >= 11
    }
    var samples = [Sample](), control = [Sample]()
    for (index, pair) in pairs.enumerated() {
      let matches = correspondences(pair, density: dense ? 2 : 1)
      let f = Point(pair.ultra.fx, pair.ultra.fy)
      if let fit = analyze(matches, f, index) { samples.append(fit) }
      if dense, let fit = analyze(matches.filter(\.originalSite), f, index) { control.append(fit) }
    }
    return (summarize(samples, checkBias: true), dense ? summarize(control, checkBias: false) : nil)
  }

  private static func summarize(_ samples: [Sample], checkBias: Bool) -> StereoFloorResult {
    var result = StereoFloorResult(reason: "Need more detail across the floor. Try brighter, even lighting.")
    result.fits = samples
    result.pairsUsed = samples.count
    result.matches = samples.reduce(0) { $0 + $1.count }
    guard samples.count >= 2 else { return result }
    let heights = samples.map(\.height).sorted()
    let spread = heights.last! - heights.first!
    let regions = samples.map(\.spread).max()!
    let height = median(heights)
    result.pairSpreadMeters = spread
    result.regionSpreadMeters = regions
    result.residualPixels = median(samples.map(\.residual))
    // Pilot repeatability gates, not estimates of absolute error.
    guard regions <= max(0.04, 0.07 * height) else {
      result.reason = String(format: "Estimates vary by %.1f cm across the floor. Keep one surface in most of the lower view.", regions * 100)
      return result
    }
    guard spread <= max(0.025, 0.04 * height) else {
      result.reason = String(format: "Estimates vary by %.1f cm between frames. Improve lighting and retry.", spread * 100)
      return result
    }
    if checkBias, samples.contains(where: { $0.heldOutBiasPixels.contains { simd_length($0) > 0.55 } }) {
      result.reason = "One area differs from the rest of the floor. Keep one surface in most of the lower view."
      return result
    }
    result.heightMeters = height
    result.accepted = true
    result.reason = "Consistent floor estimate. Check the selected surface and lens height."
    return result
  }

  private static func valid(_ f: StereoFrame) -> Bool {
    (480...4096).contains(f.width) && (270...3072).contains(f.height)
      && f.luma.count == f.width * f.height && f.pts.isFinite
      && (100...6000).contains(f.fx) && (100...6000).contains(f.fy)
      && (0..<Double(f.width)).contains(f.cx) && (0..<Double(f.height)).contains(f.cy)
  }

  private static func valid(_ p: StereoPair) -> Bool {
    let (x, y, z) = p.rotation.columns
    return abs(simd_length(p.up) - 1) < 0.01 && p.up.x < -0.65 && abs(p.up.y) < 0.25
      && (0.005...0.08).contains(simd_length(p.translation))
      && abs(simd_length(x) - 1) < 0.001 && abs(simd_length(y) - 1) < 0.001
      && abs(simd_dot(x, y)) < 0.001 && simd_distance(simd_cross(x, y), z) < 0.001
  }

  private static func median(_ values: [Double]) -> Double {
    let v = values.sorted()
    return (v[v.count / 2] + v[(v.count - 1) / 2]) * 0.5
  }

  private static func correspondences(_ pair: StereoPair, density: Int) -> [Match] {
    let a = pair.main, b = pair.ultra
    let f = Point(b.fx, b.fy), center = Point(b.cx, b.cy)
    let down = -simd_normalize(pair.up)
    var matches = [Match]()
    // Equal sampling per area, not per corner. Portrait rotates clockwise:
    // native +x is down the preview, native +y is to the viewer's left.
    for i in 0..<(16 * density) {
      for j in 0..<(14 * density) {
        let x = (0.51 + 0.027 * Double(i) / Double(density)) * Double(a.width)
        let y = (0.08 + 0.064 * Double(j) / Double(density)) * Double(a.height)
        let ray = Ray((x - a.cx) / a.fx, (y - a.cy) / a.fy, 1)
        let slope = simd_dot(ray, down)
        let base = pair.rotation * ray
        guard slope > 0.11, base.z > 0.5 else { continue }
        let shift = slope * pair.translation
        // Search around a nominal one-metre projection. Both height and
        // relative optics are fitted freely to the observed displacements.
        let guess = Fit().project(base, shift, f) + center
        guard let pixel = match(a, b, at: Point(x, y), around: guess) else { continue }
        matches.append(Match(base: base, shift: shift, pixel: pixel - center,
          quadrant: (i >= 8 * density ? 2 : 0) + (j >= 7 * density ? 1 : 0),
          originalSite: i % density == 0 && j % density == 0))
      }
    }
    return matches
  }

  private static func analyze(_ matches: [Match], _ f: Point, _ index: Int) -> Sample? {
    guard matches.count >= 32, let fit = solve(matches, f) else { return nil }
    let errors = matches.map { simd_distance(fit.project($0.base, $0.shift, f), $0.pixel) }
    let inliers = zip(matches, errors).compactMap { $1 <= 1 ? $0 : nil }
    guard inliers.count >= 28, inliers.count * 3 >= matches.count * 2,
      median(errors) < 0.55 else { return nil }
    var heights = [Double](), counts = [Int](), biases = [Point]()
    for quadrant in 0..<4 {
      let subset = matches.filter { $0.quadrant != quadrant }
      let count = inliers.filter { $0.quadrant == quadrant }.count
      guard count >= 4, let other = solve(subset, f) else { return nil }
      // Include all held-out matches so the full fit cannot mask a step
      // by discarding the disagreeing side as outliers.
      let errors = matches.filter { $0.quadrant == quadrant }.map {
        $0.pixel - other.project($0.base, $0.shift, f)
      }
      counts.append(count)
      heights.append(1 / other.inverseHeight)
      biases.append(Point(median(errors.map(\.x)), median(errors.map(\.y))))
    }
    return Sample(pairIndex: index, count: inliers.count, height: 1 / fit.inverseHeight,
      residual: median(errors), optics: fit.optics, heightLeverage: fit.heightLeverage,
      regionCounts: counts, omittedHeights: heights, heldOutBiasPixels: biases)
  }

  /// Robust reprojection fit. Eliminate the four optics terms before
  /// solving for inverse height. Reject a height indistinguishable from
  /// changing the lens model, even if the images look well registered.
  private static func solve(_ matches: [Match], _ f: Point) -> Fit? {
    var fit = Fit()
    for _ in 0..<12 {
      var normal = simd_double4x4(diagonal: .zero)
      var cross = Optics.zero, rhs = Optics.zero
      var depth = 0.0, error = 0.0
      for m in matches {
        let p = m.base + m.shift * fit.inverseHeight
        guard p.z > 0.1 else { return nil }
        let uv = Point(p.x, p.y) / p.z
        let r2 = simd_length_squared(uv)
        let diff = m.pixel - fit.project(m.base, m.shift, f)
        let w = 1 / sqrt(1 + simd_length_squared(diff) / 0.09)
        let du = (Point(m.shift.x, m.shift.y) - uv * m.shift.z) / p.z
        let radial = fit.optics.x + fit.optics.y * r2
        let dw = f * (du * radial + uv * (2 * fit.optics.y * simd_dot(uv, du)))
        let q = f * uv
        for axis in 0...1 {
          let j = axis == 0 ? Optics(q.x, q.x * r2, 1, 0) : Optics(q.y, q.y * r2, 0, 1)
          for k in 0..<4 { normal[k] += j * (w * j[k]) }
          rhs += j * (w * diff[axis])
          cross += j * (w * dw[axis])
        }
        depth += w * simd_length_squared(dw)
        error += w * simd_dot(diff, dw)
      }
      let inverse = normal.inverse
      let leverage = depth - simd_dot(cross, inverse * cross)
      guard leverage > 0.001 * depth, leverage > 0.1 else { return nil }
      fit.heightLeverage = leverage / depth
      let step = (error - simd_dot(cross, inverse * rhs)) / leverage
      fit.inverseHeight += step
      fit.optics += inverse * (rhs - step * cross)
      guard fit.inverseHeight.isFinite, simd_length(fit.optics).isFinite else { return nil }
      if abs(step) < 1e-6 { break }
    }
    guard (0.30...1.60).contains(1 / fit.inverseHeight),
      abs(fit.optics.x - 1) < 0.05, abs(fit.optics.y) < 0.15,
      abs(fit.optics.z) < 8, abs(fit.optics.w) < 8 else { return nil }
    return fit
  }

  /// Zero-mean normalized correlation on the Ultra pixel grid. Withhold
  /// flat, repetitive or ambiguous patches instead of forcing a depth.
  private static func match(_ a: StereoFrame, _ b: StereoFrame, at p: Point, around q: Point) -> Point? {
    let radius = 5, sx = 20, sy = 13
    let cx = Int(q.x.rounded()), cy = Int(q.y.rounded())
    guard cx >= sx + radius, cx < b.width - sx - radius,
      cy >= sy + radius, cy < b.height - sy - radius else { return nil }
    let n = 2 * radius + 1, size = Double(n * n)
    var patch = [Double]()
    var sum = 0.0, square = 0.0
    for j in -radius...radius {
      for i in -radius...radius {
        let x = p.x + Double(i) * a.fx / b.fx
        let y = p.y + Double(j) * a.fy / b.fy
        guard x >= 0, y >= 0, x < Double(a.width - 1), y < Double(a.height - 1) else { return nil }
        let k = Int(y) * a.width + Int(x)
        let dx = x - floor(x), dy = y - floor(y)
        func row(_ l: Int) -> Double { Double(a.luma[l]) * (1 - dx) + Double(a.luma[l + 1]) * dx }
        let value = row(k) * (1 - dy) + row(k + a.width) * dy
        patch.append(value)
        sum += value
        square += value * value
      }
    }
    let variance = square - sum * sum / size
    guard variance > 9 * size else { return nil }
    let stride = 2 * sx + 1
    var scores = [Double]()
    var best = 0
    // Compute correlation, sum and sum-of-squares over the same windows.
    // Keep the search small and use vector kernels even in diagnostic builds.
    let cols = n + 2 * sx, rows = n + 2 * sy
    var tile = [Double]()
    tile.reserveCapacity(rows * cols)
    for y in (cy - sy - radius)...(cy + sy + radius) {
      let start = y * b.width + cx - sx - radius
      for k in start..<(start + cols) { tile.append(Double(b.luma[k])) }
    }
    func filter(_ input: [Double], _ weights: [Double]) -> [Double] {
      var output = [Double](repeating: 0, count: input.count)
      vDSP_imgfirD(input, vDSP_Length(rows), vDSP_Length(cols), weights, &output,
        vDSP_Length(n), vDSP_Length(n))
      return output
    }
    let ones = [Double](repeating: 1, count: n * n)
    let total = filter(tile, ones)
    let product = filter(tile, patch)
    var squared = tile
    vDSP_vsqD(tile, 1, &squared, 1, vDSP_Length(tile.count))
    let energy = filter(squared, ones)
    for y in radius..<(rows - radius) {
      for x in radius..<(cols - radius) {
        let k = y * cols + x
        let denom = energy[k] - total[k] * total[k] / size
        let score = denom > 4 * size
          ? (product[k] - total[k] * sum / size) / sqrt(variance * denom) : -1
        if scores.isEmpty || score > scores[best] { best = scores.count }
        scores.append(score)
      }
    }
    let x = best % stride - sx, y = best / stride - sy
    let top = scores[best]
    guard top > 0.78, abs(x) < sx, abs(y) < sy else { return nil }
    for k in scores.indices where scores[k] > top - 0.035 {
      if abs(k % stride - sx - x) > 2 || abs(k / stride - sy - y) > 2 { return nil }
    }
    func peak(_ step: Int) -> Double {
      let l = scores[best - step], r = scores[best + step]
      return 0.5 * (r - l) / max(1e-10, 2 * top - l - r)
    }
    return Point(Double(cx + x) + peak(1), Double(cy + y) + peak(stride))
  }
}
