import Foundation

struct StereoHandoffResult: Codable {
  var accepted = false
  var reason = ""
  var texturedTiles = 0
  var matchedTiles = 0
  var quadrantCounts = [0, 0, 0, 0]
  var medianDriftPixels: Double?
  var p90DriftPixels: Double?
  var quadrantSpreadPixels: Double?
  var medianOffsetX: Double?
  var medianOffsetY: Double?
  var outerQuadrantCounts: [Int]?
  var usedReferenceIntrinsics: Bool?
}

/// Verify the same physical Main lens before and after changing formats. Compare
/// viewing rays, not raw pixel positions. Do not fit away a pan, zoom or slide.
/// All errors and the caller's movement limit are in the current sensor pixels.
enum StereoHandoff {
  private static let half = 5
  private static let side = 2 * half + 1

  /// The format field of view is a nominal value. If the recording has no
  /// intrinsic matrix, test the fixed hypothesis that both 1× Main images
  /// share the same native pixel grid. Never estimate a warp from the matches.
  static func mainView(
    reference: StereoFrame, current: StereoFrame, measured: Bool, stable: Bool
  ) -> StereoHandoffResult {
    if measured { return verify(reference: reference, current: current) }
    guard stable, valid(reference), valid(current),
      reference.width == 1920, reference.height == 1080,
      current.width == reference.width, current.height == reference.height,
      abs(reference.fx / current.fx - 1) <= 0.02,
      abs(reference.fy / current.fy - 1) <= 0.02,
      abs(reference.cx - current.cx) <= 8, abs(reference.cy - current.cy) <= 8
    else { return StereoHandoffResult(reason: "Couldn’t confirm the Main camera format. Retry the check.") }

    let shared = StereoFrame(width: current.width, height: current.height, luma: current.luma,
      fx: reference.fx, fy: reference.fy, cx: reference.cx, cy: reference.cy, pts: current.pts)
    var result = verify(reference: reference, current: shared, maxDriftPixels: 2.5)
    result.usedReferenceIntrinsics = true
    if result.accepted, result.outerQuadrantCounts?.contains(0) != false {
      result.accepted = false
      result.reason = "Too few landmarks near the edges. Include the mat edges in view."
    }
    return result
  }

  static func verify(
    reference: StereoFrame, current: StereoFrame, maxDriftPixels: Double = 4
  ) -> StereoHandoffResult {
    var result = StereoHandoffResult()
    func reject(_ message: String) -> StereoHandoffResult {
      result.reason = message
      return result
    }
    guard valid(reference), valid(current), maxDriftPixels.isFinite, maxDriftPixels > 0,
      maxDriftPixels <= 12
    else { return reject("Missing or invalid camera data. Repeat setup.") }

    let pitch = max(1, current.width / 900)
    let search = max(8, Int(ceil(maxDriftPixels)) + 5)
    let border = half * pitch + search
    var outer = [0, 0, 0, 0]
    var groups = [[SIMD2<Double>]](repeating: [], count: 4)
    for row in 0..<6 {
      for col in 0..<8 {
        // At most one vote per tile. Rank candidates on the reference only.
        // An occluded or ambiguous peak can give way to a second landmark,
        // but a distinctive match counts even if its motion is large.
        var candidates = [(x: Int, y: Int, patch: [Double], strength: Double)]()
        for i in 1...3 {
          for j in 1...3 {
            let x = (4 * col + i) * current.width / 32
            let y = (4 * row + j) * current.height / 24
            guard x >= border, x < current.width - border,
              y >= border, y < current.height - border,
              let patch = projectedPatch(reference, current, x: x, y: y, pitch: pitch)
            else { continue }
            let strength = texture(patch)
            if strength > 25 { candidates.append((x, y, patch, strength)) }
          }
        }
        guard !candidates.isEmpty else { continue }
        result.texturedTiles += 1
        candidates.sort { $0.strength > $1.strength }
        for point in candidates.prefix(3) {
          if let delta = match(
            point.patch, current, x: point.x, y: point.y, pitch: pitch, radius: search)
          {
            let quadrant = (row / 3) * 2 + col / 4
            groups[quadrant].append(delta)
            if row == 0 || row == 5 || col == 0 || col == 7 { outer[quadrant] += 1 }
            break
          }
        }
      }
    }

    let offsets = groups.flatMap { $0 }
    result.matchedTiles = offsets.count
    result.outerQuadrantCounts = outer
    result.quadrantCounts = groups.map(\.count)
    guard offsets.count >= 16, offsets.count * 2 >= result.texturedTiles,
      groups.allSatisfy({ $0.count >= 3 })
    else { return reject("Too few distinct features across the view. Check lighting and repeat setup.") }

    let drift = offsets.map { hypot($0.x, $0.y) }.sorted()
    let median = drift[drift.count / 2]
    let p90 = drift[(drift.count * 9) / 10]
    result.medianOffsetX = offsets.map(\.x).sorted()[offsets.count / 2]
    result.medianOffsetY = offsets.map(\.y).sorted()[offsets.count / 2]
    result.medianDriftPixels = median
    result.p90DriftPixels = p90
    let centers = groups.map { group in
      SIMD2(group.map(\.x).sorted()[group.count / 2], group.map(\.y).sorted()[group.count / 2])
    }
    var spread = 0.0
    for a in centers {
      for b in centers { spread = max(spread, hypot(a.x - b.x, a.y - b.y)) }
    }
    result.quadrantSpreadPixels = spread
    guard median <= maxDriftPixels, p90 <= maxDriftPixels + 1,
      spread <= maxDriftPixels
    else { return reject("The two views don’t line up. Keep the stand still and retry.") }
    result.accepted = true
    result.reason = "The Main camera view matches."
    return result
  }

  private static func valid(_ f: StereoFrame) -> Bool {
    (160...8192).contains(f.width) && (96...f.width).contains(f.height)
      && f.luma.count == f.width * f.height && f.pts.isFinite
      && (0.1...5).contains(f.fx / Double(f.width))
      && (0.1...5).contains(f.fy / Double(f.width))
      && (0..<Double(f.width)).contains(f.cx) && (0..<Double(f.height)).contains(f.cy)
  }

  /// Pull a patch into current pixel coordinates using both intrinsics. The
  /// margin leaves room for bilinear interpolation even with a changed crop.
  private static func projectedPatch(
    _ ref: StereoFrame, _ cur: StereoFrame, x: Int, y: Int, pitch: Int
  ) -> [Double]? {
    let sx = ref.fx / cur.fx, sy = ref.fy / cur.fy
    let u = ref.cx + (Double(x) - cur.cx) * sx
    let v = ref.cy + (Double(y) - cur.cy) * sy
    let dx = sx * Double(pitch), dy = sy * Double(pitch)
    guard u - Double(half) * dx >= 0, u + Double(half) * dx < Double(ref.width - 1),
      v - Double(half) * dy >= 0, v + Double(half) * dy < Double(ref.height - 1)
    else { return nil }
    var patch = [Double]()
    patch.reserveCapacity(side * side)
    for j in -half...half {
      let py = v + Double(j) * dy, iy = Int(py)
      let wy = py - Double(iy)
      for i in -half...half {
        let px = u + Double(i) * dx, ix = Int(px)
        let wx = px - Double(ix)
        let k = iy * ref.width + ix
        let a = Double(ref.luma[k]) * (1 - wx) + Double(ref.luma[k + 1]) * wx
        let b = Double(ref.luma[k + ref.width]) * (1 - wx) + Double(ref.luma[k + ref.width + 1]) * wx
        patch.append(a * (1 - wy) + b * wy)
      }
    }
    return patch
  }

  // Smaller eigenvalue of the gradient covariance. A straight edge alone
  // cannot locate motion along its length.
  private static func texture(_ patch: [Double]) -> Double {
    var xx = 0.0, yy = 0.0, xy = 0.0
    for j in 1..<(side - 1) {
      for i in 1..<(side - 1) {
        let k = j * side + i
        let dx = patch[k + 1] - patch[k - 1], dy = patch[k + side] - patch[k - side]
        xx += dx * dx
        yy += dy * dy
        xy += dx * dy
      }
    }
    return (xx + yy - hypot(xx - yy, 2 * xy)) / (2 * Double((side - 2) * (side - 2)))
  }

  // Zero-mean normalized correlation tolerates a changed exposure. Reject a
  // second plausible peak elsewhere and peaks clipped by the search window.
  private static func match(
    _ patch: [Double], _ frame: StereoFrame, x: Int, y: Int, pitch: Int, radius: Int
  ) -> SIMD2<Double>? {
    let n = Double(patch.count), mean = patch.reduce(0, +) / Double(patch.count)
    let centered = patch.map { $0 - mean }
    let norm = centered.reduce(0) { $0 + $1 * $1 }
    guard norm > n * 25 else { return nil }
    let width = radius * 2 + 1
    var scores = [Double](repeating: -1, count: width * width)
    var peak = 0
    for j in -radius...radius {
      for i in -radius...radius {
        var sum = 0.0, sq = 0.0, dot = 0.0, index = 0
        for r in -half...half {
          var k = (y + j + r * pitch) * frame.width + x + i - half * pitch
          for _ in 0..<side {
            let value = Double(frame.luma[k])
            sum += value
            sq += value * value
            dot += value * centered[index]
            k += pitch
            index += 1
          }
        }
        let variance = sq - sum * sum / n
        guard variance > n * 16 else { continue }
        let slot = (j + radius) * width + i + radius
        scores[slot] = dot / sqrt(variance * norm)
        if scores[slot] > scores[peak] { peak = slot }
      }
    }
    let u = peak % width, v = peak / width
    guard u > 0, u < width - 1, v > 0, v < width - 1, scores[peak] >= 0.78 else { return nil }
    for k in scores.indices where abs(k % width - u) > 2 || abs(k / width - v) > 2 {
      if scores[k] > scores[peak] - 0.045 { return nil }
    }
    func refine(_ step: Int) -> Double {
      let left = scores[peak - step], right = scores[peak + step]
      let curvature = 2 * scores[peak] - left - right
      return curvature > 1e-6 ? (right - left) / (2 * curvature) : 0
    }
    return SIMD2(Double(u - radius) + refine(1), Double(v - radius) + refine(width))
  }
}
