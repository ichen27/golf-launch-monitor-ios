import Accelerate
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
  // Optional so older numeric reports and saved attempts still decode.
  var majorSpread: Double?
  var minorSpread: Double?
  var lowerMatches: Int?
  var scaleOrRollDriftPixels: Double?
  var legacyCoveragePassed: Bool?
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
    reference: StereoFrame, current: StereoFrame, measured: Bool, stable: Bool,
    portrait: Bool = false
  ) -> StereoHandoffResult {
    if measured { return verify(reference: reference, current: current, portrait: portrait) }
    guard stable, valid(reference), valid(current),
      reference.width == 1920, reference.height == 1080,
      current.width == reference.width, current.height == reference.height,
      abs(reference.fx / current.fx - 1) <= 0.02,
      abs(reference.fy / current.fy - 1) <= 0.02,
      // At 240 fps this center is a placeholder at the midpoint of the
      // frame. Use a 1% plausibility check for it, then require agreement
      // on the unmodified pixel grid with the same 2.5-pixel drift limit.
      abs(reference.cx - current.cx) <= Double(current.width) * 0.01,
      abs(reference.cy - current.cy) <= Double(current.height) * 0.01
    else { return StereoHandoffResult(reason: "Couldn’t confirm the Main camera format. Retry the check.") }

    let shared = StereoFrame(width: current.width, height: current.height, luma: current.luma,
      fx: reference.fx, fy: reference.fy, cx: reference.cx, cy: reference.cy, pts: current.pts)
    return requirePerimeter(verify(reference: reference, current: shared,
      maxDriftPixels: 2.5, portrait: portrait))
  }

  /// AR is typically 4:3, whereas high-speed Main is 16:9. Compare rays
  /// with measured intrinsics when available. Otherwise test exactly one
  /// centered sensor crop. Never infer a scale or translation from the scene.
  static func arView(reference: StereoFrame, current: StereoFrame, measured: Bool,
    cropped: StereoTrial.Lens, portrait: Bool) -> StereoHandoffResult {
    guard valid(reference), valid(current), current.width == 1920, current.height == 1080 else {
      return StereoHandoffResult(reason: "Unable to compare AR and Main. Scan again.")
    }
    var target = current
    if !measured {
      guard abs(cropped.fx / current.fx - 1) <= 0.02, abs(cropped.fy / current.fy - 1) <= 0.02,
        abs(cropped.cx - current.cx) <= 19.2, abs(cropped.cy - current.cy) <= 10.8 else {
        return StereoHandoffResult(reason: "AR and Main framing differ. Check the lens and scan again.")
      }
      target = StereoFrame(width: current.width, height: current.height, luma: current.luma,
        fx: cropped.fx, fy: cropped.fy, cx: cropped.cx, cy: cropped.cy, pts: current.pts)
    }
    // Short exposures can make sensor noise look like distinct landmarks.
    // Filter in native pixels without resizing or changing the drift limits.
    let result = verify(reference: smoothed(reference), current: smoothed(target),
      maxDriftPixels: measured ? 4 : 2.5, portrait: portrait, samplePitch: 4)
    return measured ? result : requirePerimeter(result)
  }

  private static func smoothed(_ frame: StereoFrame) -> StereoFrame {
    var out = [UInt8](repeating: 0, count: frame.luma.count)
    let status = frame.luma.withUnsafeBytes { src in
      out.withUnsafeMutableBytes { dst in
        var a = vImage_Buffer(data: UnsafeMutableRawPointer(mutating: src.baseAddress),
          height: UInt(frame.height), width: UInt(frame.width), rowBytes: frame.width)
        var b = vImage_Buffer(data: dst.baseAddress, height: a.height, width: a.width, rowBytes: a.rowBytes)
        return vImageBoxConvolve_Planar8(&a, &b, nil, 0, 0, 3, 3, 0, vImage_Flags(kvImageEdgeExtend))
      }
    }
    guard status == kvImageNoError else { return frame }
    return StereoFrame(width: frame.width, height: frame.height, luma: out,
      fx: frame.fx, fy: frame.fy, cx: frame.cx, cy: frame.cy, pts: frame.pts)
  }

  private static func requirePerimeter(_ value: StereoHandoffResult) -> StereoHandoffResult {
    var result = value
    result.usedReferenceIntrinsics = true
    if let outer = result.outerQuadrantCounts {
      result.legacyCoveragePassed = result.legacyCoveragePassed == true && !outer.contains(0)
      // Nominal intrinsics need support near the perimeter to expose crop.
      if result.accepted && outer.reduce(0, +) < 3 {
        result.accepted = false
        result.reason = "Include more of the mat edges so Main can verify the framing."
      }
    }
    return result
  }

  static func verify(
    reference: StereoFrame, current: StereoFrame, maxDriftPixels: Double = 4,
    portrait: Bool = false, samplePitch: Int? = nil
  ) -> StereoHandoffResult {
    var result = StereoHandoffResult()
    func reject(_ message: String) -> StereoHandoffResult {
      result.reason = message
      return result
    }
    guard valid(reference), valid(current), maxDriftPixels.isFinite, maxDriftPixels > 0,
      maxDriftPixels <= 12
    else { return reject("Missing or invalid camera data. Repeat setup.") }

    let pitch = min(4, max(1, samplePitch ?? (current.width / 900)))
    let search = max(8, Int(ceil(maxDriftPixels)) + 5)
    let border = half * pitch + search
    var sites = [Site]()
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
            sites.append(Site(column: col, row: row, pixel: SIMD2(Double(point.x), Double(point.y)),
              offset: delta))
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
    let enough = offsets.count >= 16 && offsets.count * 2 >= result.texturedTiles
    result.legacyCoveragePassed = enough && groups.allSatisfy { $0.count >= 3 }
    guard enough else {
      return reject("Too few reliable matches. Show more of the mat or improve lighting.")
    }

    let coverage = support(sites)
    result.majorSpread = coverage.major
    result.minorSpread = coverage.minor
    let lower = sites.filter { portrait ? $0.column >= 4 : $0.row >= 3 }.count
    result.lowerMatches = lower
    // Require some evidence on the mat side of the preview. A wall alone
    // cannot verify the view of the hitting surface after a sideways slide.
    guard lower >= 4 else { return reject("Include more of the mat in the lower view.") }
    guard coverage.major >= 0.20, coverage.minor >= 0.105 else {
      return reject("Matches are too close together. Include more of the mat and its edges.")
    }

    let drift = offsets.map { hypot($0.x, $0.y) }.sorted()
    let median = drift[drift.count / 2]
    let p90 = drift[(drift.count * 9) / 10]
    result.medianOffsetX = offsets.map(\.x).sorted()[offsets.count / 2]
    result.medianOffsetY = offsets.map(\.y).sorted()[offsets.count / 2]
    result.medianDriftPixels = median
    result.p90DriftPixels = p90
    // Retain the original regional drift check wherever a median has support.
    let centers = groups.filter { $0.count >= 3 }.map { group in
      SIMD2(group.map(\.x).sorted()[group.count / 2], group.map(\.y).sorted()[group.count / 2])
    }
    var spread = 0.0
    for a in centers {
      for b in centers { spread = max(spread, hypot(a.x - b.x, a.y - b.y)) }
    }
    result.quadrantSpreadPixels = spread
    let radius = hypot(Double(current.width), Double(current.height)) * 0.5
    guard let change = framingChange(sites, radius: radius) else {
      return reject("Matches are too close together. Include more of the mat and its edges.")
    }
    result.scaleOrRollDriftPixels = change
    guard median <= maxDriftPixels, p90 <= maxDriftPixels + 1,
      spread <= maxDriftPixels, change <= maxDriftPixels
    else { return reject("The two views don’t line up. Keep the stand still and retry.") }
    result.accepted = true
    result.reason = "The Main camera view matches."
    return result
  }

  private struct Site {
    let column, row: Int
    let pixel, offset: SIMD2<Double>
  }

  /// Standard deviations along the two principal axes of the occupied
  /// tiles, in fractions of the frame. Use tile centers so the strongest
  /// corner inside one tile cannot increase its vote. A full half-frame
  /// spans about 0.28 and 0.14. A two-row stripe spans only 0.083 across.
  private static func support(_ sites: [Site]) -> (major: Double, minor: Double) {
    let points = sites.map { SIMD2(Double($0.column) / 8, Double($0.row) / 6) }
    let n = Double(points.count)
    let mean = points.reduce(.zero, +) / n
    var xx = 0.0, yy = 0.0, xy = 0.0
    for point in points {
      let p = point - mean
      xx += p.x * p.x
      yy += p.y * p.y
      xy += p.x * p.y
    }
    let gap = hypot(xx - yy, 2 * xy)
    return (sqrt((xx + yy + gap) / (2 * n)), sqrt(max(0, xx + yy - gap) / (2 * n)))
  }

  /// A pan can hide a small crop in a partial view. Across distant pairs,
  /// project the offset difference along and across the original baseline
  /// to estimate fractional scale change and rotation. Express the median
  /// effect at a frame corner. Never correct or subtract the observed drift.
  private static func framingChange(_ sites: [Site], radius: Double) -> Double? {
    var scales = [Double](), turns = [Double]()
    for i in sites.indices {
      for j in sites.indices where j < i {
        let b = sites[i].pixel - sites[j].pixel
        let d = sites[i].offset - sites[j].offset
        let squared = b.x * b.x + b.y * b.y
        guard squared >= 0.36 * radius * radius else { continue }
        scales.append((b.x * d.x + b.y * d.y) / squared)
        turns.append((b.x * d.y - b.y * d.x) / squared)
      }
    }
    guard scales.count >= 8 else { return nil }
    let mid = scales.count / 2
    return radius * hypot(scales.sorted()[mid], turns.sorted()[mid])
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
