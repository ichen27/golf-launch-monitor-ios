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

  /// Main and AR both use the wide camera at 1×. Test one physical model:
  /// a centered aspect crop followed by a single change of sensor scale.
  /// A measured Main matrix takes priority, with no parameters fitted.
  static func arView(reference: StereoFrame, frames: [StereoFrame], cadence: StereoCadence,
    measured: Bool, cropped: StereoTrial.Lens, portrait: Bool,
    mapping: inout StereoTrial.ARMapping) -> StereoHandoffResult {
    guard valid(reference), let final = frames.last, frames.count == 5,
      mapping.frameTimes == frames.map(\.pts),
      mapping.validTimes(.init(final), cadence: cadence),
      frames.allSatisfy({ valid($0) && $0.width == 1920 && $0.height == 1080
        && abs($0.fx - final.fx) <= 2 && abs($0.fy - final.fy) <= 2
        && abs($0.cx - final.cx) <= 2 && abs($0.cy - final.cy) <= 2 })
    else { return StereoHandoffResult(reason: "Main needs five steady frames. Let focus settle and scan again.") }

    let ref = smoothed(reference)
    let images = frames.map(smoothed)
    let pixels = average(images)
    func target(_ lens: StereoTrial.Lens) -> StereoFrame {
      StereoFrame(width: 1920, height: 1080, luma: pixels, fx: lens.fx, fy: lens.fy,
        cx: lens.cx, cy: lens.cy, pts: final.pts)
    }
    var current = target(.init(final))
    if !measured {
      // The format FOV only seeds the search. Preserve the AR principal
      // point relative to the center of the active sensor, in scaled pixels.
      let initial = final.fx / cropped.fx
      guard (0.88...1.13).contains(initial) else {
        return StereoHandoffResult(reason: "The AR and Main lens formats are incompatible.")
      }
      let nominal = target(StereoTrial.ARMapping.project(cropped, scale: initial, time: final.pts))
      let fit = landmarks(reference: ref, current: nominal, pitch: 4, search: 8, grid: .fit)
      mapping.fitTiles = fit.textured
      guard let scale = fittedScale(fit.sites, initial: initial, mapping: &mapping) else {
        return StereoHandoffResult(reason: "Couldn’t measure the AR scale. Keep several distinct edges in view.")
      }
      mapping.scale = scale
      let lens = StereoTrial.ARMapping.project(cropped, scale: scale, time: final.pts)
      guard mapping.plausible(lens, main: .init(final)) else {
        return StereoHandoffResult(reason: "The measured view is outside the Main lens range. Check the camera setup.")
      }
      current = target(lens)
    }

    // Choose validation regions before fitting. No landmark in this set
    // can change the estimated lens, even if verification fails.
    let grid: Grid = measured ? .all : .heldOut
    let limit = measured ? 4.0 : 2.5
    let evidence = landmarks(reference: ref, current: current, pitch: 4, search: 9, grid: grid)
    var result = evaluate(evidence, current: current, maxDriftPixels: limit, portrait: portrait)
    if !measured { result = requirePerimeter(result, referenceLens: false) }
    guard result.accepted else { return result }

    // The average improves contrast but could hide a brief pan. Compare the
    // same independent AR patches with every original observation as well.
    for frame in images {
      var distances = [Double]()
      for site in evidence.sites {
        let x = Int(site.pixel.x), y = Int(site.pixel.y)
        guard let patch = projectedPatch(ref, current, x: x, y: y, pitch: 4),
          let delta = match(patch, frame, x: x, y: y, pitch: 4, radius: 8) else { continue }
        distances.append(hypot(delta.x, delta.y))
      }
      mapping.frameMatches.append(distances.count)
      guard distances.count >= StereoTrial.ARMapping.minimumMatches(evidence.sites.count) else {
        result.accepted = false
        result.reason = "Main lost sight of the AR landmarks. Keep the view clear through setup."
        return result
      }
      let drift = distances.sorted()[distances.count / 2]
      mapping.frameDriftPixels.append(drift)
      if drift > limit {
        result.accepted = false
        result.reason = "The view changed during the five frames. Keep the stand steady."
        return result
      }
    }
    return result
  }

  /// Median radial displacement estimates magnification without estimating
  /// a free translation. Require agreement across widely separated locations.
  private static func fittedScale(_ sites: [Site], initial: Double,
    mapping: inout StereoTrial.ARMapping) -> Double? {
    let center = SIMD2(959.5, 539.5)
    let usable = sites.filter { hypot($0.pixel.x - center.x, $0.pixel.y - center.y) >= 180 }
    let slopes = usable.map { site -> Double in
      let r = site.pixel - center
      return (r.x * site.offset.x + r.y * site.offset.y) / (r.x * r.x + r.y * r.y)
    }.sorted()
    guard slopes.count >= 7 else { return nil }
    let slope = slopes[slopes.count / 2]
    let agreeing = usable.filter { site in
      let residual = site.offset - (site.pixel - center) * slope
      return hypot(residual.x, residual.y) <= 3
    }
    mapping.fitMatches = agreeing.count
    guard agreeing.count >= 7, agreeing.count * 2 >= usable.count else { return nil }
    let coverage = support(agreeing)
    guard coverage.major >= 0.20, coverage.minor >= 0.105 else { return nil }
    return initial * (1 + slope)
  }

  private static func average(_ frames: [StereoFrame]) -> [UInt8] {
    let count = frames[0].luma.count
    let n = vDSP_Length(count)
    var sum = [Float](repeating: 0, count: count)
    var temp = sum
    var result = [UInt8](repeating: 0, count: count)
    for frame in frames {
      vDSP_vfltu8(frame.luma, 1, &temp, 1, n)
      vDSP_vadd(temp, 1, sum, 1, &sum, 1, n)
    }
    var divisor = Float(frames.count)
    vDSP_vsdiv(sum, 1, &divisor, &temp, 1, n)
    vDSP_vfixru8(temp, 1, &result, 1, n)
    return result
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

  private static func requirePerimeter(_ value: StereoHandoffResult, referenceLens: Bool = true) -> StereoHandoffResult {
    var result = value
    result.usedReferenceIntrinsics = referenceLens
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
    guard valid(reference), valid(current), maxDriftPixels.isFinite, maxDriftPixels > 0,
      maxDriftPixels <= 12
    else { return StereoHandoffResult(reason: "Missing or invalid camera data. Repeat setup.") }

    let pitch = min(4, max(1, samplePitch ?? (current.width / 900)))
    let search = max(8, Int(ceil(maxDriftPixels)) + 5)
    let evidence = landmarks(reference: reference, current: current, pitch: pitch, search: search, grid: .all)
    return evaluate(evidence, current: current, maxDriftPixels: maxDriftPixels, portrait: portrait)
  }

  private enum Grid { case all, fit, heldOut }

  private struct Evidence {
    let grid: Grid
    var textured = 0
    var sites = [Site]()
  }

  private static func landmarks(reference: StereoFrame, current: StereoFrame,
    pitch: Int, search: Int, grid: Grid) -> Evidence {
    var evidence = Evidence(grid: grid)
    let border = half * pitch + search
    for row in 0..<6 {
      for col in 0..<8 {
        if grid != .all && ((row + col).isMultiple(of: 2) != (grid == .fit)) { continue }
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
        evidence.textured += 1
        candidates.sort { $0.strength > $1.strength }
        for point in candidates.prefix(3) {
          let pixel = SIMD2(Double(point.x), Double(point.y))
          // Allow radial displacement implied by the 2% Main focal uncertainty
          // only during fitting. Validation retains the original search radius.
          let r = pixel - SIMD2(959.5, 539.5)
          let radius = grid == .fit ? Int(ceil(0.021 * hypot(r.x, r.y))) + 4 : search
          guard min(point.x, current.width - 1 - point.x, point.y, current.height - 1 - point.y)
            >= half * pitch + radius else { continue }
          if let delta = match(point.patch, current, x: point.x, y: point.y, pitch: pitch,
            radius: radius, radial: grid == .fit ? r : nil) {
            evidence.sites.append(Site(column: col, row: row, pixel: pixel, offset: delta))
            break
          }
        }
      }
    }
    return evidence
  }

  private static func evaluate(_ evidence: Evidence, current: StereoFrame,
    maxDriftPixels: Double, portrait: Bool) -> StereoHandoffResult {
    var result = StereoHandoffResult()
    func reject(_ message: String) -> StereoHandoffResult {
      result.reason = message
      return result
    }
    let sites = evidence.sites
    result.texturedTiles = evidence.textured
    var outer = [0, 0, 0, 0]
    var groups = [[SIMD2<Double>]](repeating: [], count: 4)
    for site in sites {
      let col = site.column, row = site.row
      let quadrant = (row / 3) * 2 + col / 4
      groups[quadrant].append(site.offset)
      if row == 0 || row == 5 || col == 0 || col == 7 { outer[quadrant] += 1 }
    }
    let offsets = groups.flatMap { $0 }
    result.matchedTiles = offsets.count
    result.outerQuadrantCounts = outer
    result.quadrantCounts = groups.map(\.count)
    let minimum = evidence.grid == .heldOut ? 9 : 16
    let enough = offsets.count >= minimum && offsets.count * 2 >= result.texturedTiles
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
    guard lower >= (evidence.grid == .heldOut ? 2 : 4) else { return reject("Include more of the mat in the lower view.") }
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
    _ patch: [Double], _ frame: StereoFrame, x: Int, y: Int, pitch: Int, radius: Int, radial: SIMD2<Double>? = nil
  ) -> SIMD2<Double>? {
    let n = Double(patch.count), mean = patch.reduce(0, +) / Double(patch.count)
    let centered = patch.map { $0 - mean }
    let norm = centered.reduce(0) { $0 + $1 * $1 }
    guard norm > n * 25 else { return nil }
    let width = radius * 2 + 1
    var scores = [Double](repeating: -1, count: width * width)
    var peak = 0
    let band = radial.map { 5 * hypot($0.x, $0.y) } ?? 0
    for j in -radius...radius {
      for i in -radius...radius {
        if let radial, abs(radial.x * Double(j) - radial.y * Double(i)) > band { continue }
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
