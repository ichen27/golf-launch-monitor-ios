import Foundation
import simd

/// Trail-arm portrait only. All coordinates are in the upright 540 × 960 camera.
enum PortraitSolver {
  private static let width = 464, height = 192, radius = 0.021335
  private typealias XY = SIMD2<Double>
  private typealias XYZ = SIMD3<Double>
  private typealias Parameters = SIMD4<Double>
  private static let model = Result { try PortraitForest("PortraitSolver.bin") }
  private static let zoneModel = Result { try PortraitForest("PortraitZone.bin") }

  #if os(macOS)
    // Experimental station weights are only for the offline benchmark.
    private static let residualModel = Result {
      try PortraitForest("PortraitResidual.bin", residual: true)
    }
  #endif
  private static let shadowModel = Result {
    try PortraitForest("PortraitShadow.bin", residual: true)
  }

  /// Compare inferred delivery only. Missing or damaged weights must never drop a shot.
  static func comparison(_ station: [Double]) -> [Double]? {
    guard station.count == 128, station[39] == 1,
      let comparison = try? shadowModel.get().correct(station),
      comparison.prefix(3).elementsEqual(station.prefix(3))
    else { return nil }
    return comparison
  }

  // This source also builds as a standalone macOS solver. Keep its limit
  // aligned with Calibration.teeRangeMM in the iOS parity tests.
  static let teeRangeMM = 0...102

  static func solve(
    frames: [[UInt8]], candidates: [[[Double]]], address: [Double], eye: [Double],
    matrix: [[Double]], focal: Double, offset: [Int], scan: Double, exposure: Double, club: String,
    teeMM: Int? = nil, launchOnly: Bool = false, locked: Bool = false, recovered: Bool = false
  ) throws -> (values: [Double], track: [[Double]], clubFromLaunch: Bool, station: [Double],
    pixelErrors: SIMD3<Double>?, visibleClubFrames: Int, centersOnly: Bool)? {
    guard eye.count == 3, eye.allSatisfy(\.isFinite),
      matrix.count == 3, matrix.allSatisfy({ $0.count == 3 && $0.allSatisfy(\.isFinite) }),
      offset.count == 2,
      (0...540 - width).contains(offset[0]), (0...960 - height).contains(offset[1]),
      (0...0.01).contains(scan), (0...0.01).contains(exposure),
      focal.isFinite, focal > 0
    else { return nil }
    let camera = XYZ(eye)
    let diameter = 2 * radius * focal / length(camera)
    guard let path = trackedBall(
      frames, candidates, address: address, size: diameter, locked: locked,
      recovered: recovered && locked)
    else { return nil }
    let point = XY(address)
    let rotation = simd_double3x3(rows: matrix.map { XYZ($0) })
    let tee = teeMM ?? (club == "Driver" ? 35 : 0)
    guard teeRangeMM.contains(tee) else { return nil }
    let ball = XYZ(0, 0, radius + Double(tee) / 1000)
    let start = rotation * (ball - camera)
    guard start.z > 0.25 else { return nil }
    // The fixed-station forests learned the apparent drift at a 48 cm
    // lateral offset. Test the camera position relative to its optical
    // heading so that marking a different target cannot change the station.
    let yaw = atan2(matrix[2][1], matrix[2][0])
    let across = camera.y * cos(yaw) - camera.x * sin(yaw)
    let offStation = abs(across + 0.48) > 0.08 && PortraitForest.hasZone
    var features = launch(
      path, start: start, rotation: rotation, focal: focal,
      offset: XY(Double(offset[0]), Double(offset[1])), scan: scan, centersOnly: offStation)
    // Reject incoherent projections (mean absolute fit residual in pixels)
    // and tracks crossing the image sideways, before any learned correction.
    guard features[4] < 3, abs(features[2]) < 45 else { return nil }
    if launchOnly {
      // Keep only the velocity fitted to this ball track. No substitute club,
      // silhouettes, residual model, impact network or flight projection.
      guard features.allSatisfy(\.isFinite), (1...230).contains(features[0]),
        features[1] > 0, features[1] < 90 else { return nil }
      return (Array(features.prefix(3)), path.map(\.row), false, [], nil, 0, offStation)
    }
    var motion = silhouette(frames, address: point, diameter: diameter)
    let clubFromLaunch = offStation && !alignClub(&motion, across: across, height: camera.z)
    let forest = try (clubFromLaunch ? zoneModel : model).get()
    guard let clubData = forest.clubs[club] else { return nil }
    features += clubData + [scan, exposure, diameter]
    features += motion
    guard features.allSatisfy(\.isFinite) else { return nil }
    var values = try forest.predict(features, geometricLaunch: offStation)
    guard values.allSatisfy(\.isFinite), values[0] > 0, values[3] > 0,
      values[10] >= 0
    else { return nil }
    let track = path.map(\.row)
    // Compare depth from apparent size with the center-only fit. The second
    // solution shares the track, clock and projection with the primary fit.
    #if os(macOS)
      let alternate = launch(
        path, start: start, rotation: rotation, focal: focal,
        offset: XY(Double(offset[0]), Double(offset[1])), scan: scan, centersOnly: !offStation)
    #else
      // The on-device comparison uses only the first twelve measurements.
      let alternate = features
    #endif
    var station = values + Array(features.prefix(19))
    station += [
      camera.x, camera.y, camera.z, yaw, matrix[2][2], Double(tee), across,
      offStation ? 1 : 0, clubFromLaunch ? 1 : 0,
    ]
    station += Array(alternate.prefix(5))
    station += (0..<3).map { alternate[$0] - features[$0] }
    station += motion
    #if os(macOS)
      if PortraitForest.hasResidual {
        values = try residualModel.get().correct(station)
      }
    #endif
    // Preserve only uncertainties from the winning track. Keep the five
    // columns consumed by optical rotation and archived replay unchanged.
    let errors = path.compactMap(\.pixelErrors)
    let mean = errors.isEmpty ? nil : errors.reduce(SIMD3<Double>.zero, +) / Double(errors.count)
    let visible = stride(from: 8, to: motion.count, by: 10).filter { motion[$0] > 0 }.count
    return (values, track, clubFromLaunch, station, mean, visible, offStation)
  }

  // Approximate the depth of the club at ground level from the lower edge
  // of its silhouette. Translate centroid and bounds back to the training
  // view in ball diameters. A distant leg or stationary blob is a poor cue.
  static func alignClub(_ motion: inout [Double], across: Double, height: Double) -> Bool {
    guard motion.count == 80, height > 0, across.isFinite else { return false }
    let shear = (0.48 + across) / height
    var nearest = Double.infinity
    var farthest = 0.0
    var top = Double.infinity
    var bottom = -Double.infinity
    var observed = 0
    for j in stride(from: 0, to: motion.count, by: 10) where motion[j + 8] > 0 {
      let base = motion[j + 7]
      let shift = shear * base
      for k in [j, j + 5, j + 6] { motion[k] += shift }
      nearest = min(nearest, abs(motion[j]))
      farthest = max(farthest, abs(motion[j]))
      top = min(top, base)
      bottom = max(bottom, base)
      observed += 1
    }
    return observed >= 4 && nearest < 1 && farthest < 10 && bottom - top > 3
  }

  // Foam shares the visual tracker only. Its short flight and pre-impact
  // delivery are fitted independently of the regulation regressors.
  static func ballTrack(
    frames: [[UInt8]], candidates: [[[Double]]], address: [Double], diameter: Double,
    times: ArraySlice<Double>? = nil
  ) -> [[Double]]? {
    // Use the validated camera cadence for linking. Saved track rows must still
    // index actual movie samples for foamDetections and the replay overlay.
    let ticks = times.map { samples in
      let start = samples.first ?? 0
      return samples.map { (($0 - start) * 240).rounded() }
    }
    return trackedBall(frames, candidates, address: address, size: diameter, ticks: ticks)?.map(\.row)
  }

  private static func trackedBall(
    _ frames: [[UInt8]], _ candidates: [[[Double]]], address: [Double], size: Double,
    ticks: [Double]? = nil, locked: Bool = false, recovered: Bool = false
  ) -> [Dot]? {
    guard frames.count == 16, frames.allSatisfy({ $0.count == width * height }),
      candidates.count == 16,
      candidates.allSatisfy({ frame in
        frame.allSatisfy { $0.count >= 4 && $0.prefix(4).allSatisfy(\.isFinite) }
      }),
      address.count == 2, (0..<Double(width)).contains(address[0]),
      (0..<Double(height)).contains(address[1]),
      (2...60).contains(size)
    else { return nil }
    if let ticks {
      guard ticks.count == frames.count,
        zip(ticks, ticks.dropFirst()).allSatisfy({ (1...4).contains($1 - $0) })
      else { return nil }
    }
    return candidatePath(
      candidates, frames: frames, address: XY(address), size: size, ticks: ticks, locked: locked,
      locating: recovered)
  }

  private struct Dot {
    var row: [Double] { [frame, xy.x, xy.y, diameter, confidence] }
    let frame: Double
    let tick: Double
    let xy: XY
    let diameter: Double
    let confidence: Double
    let pixelErrors: SIMD3<Double>?
  }

  // A club highlight can score well in every frame and stay in view longer than
  // the ball. Compare the compact, bright core with its immediate surroundings
  // and the ball at address. Sample the original luma, before any normalization.
  private static func appearance(
    _ pixels: [UInt8], at xy: XY, diameter: Double, reference: Double
  ) -> (brightness: Double, quality: Double) {
    let reach = Int(ceil(diameter))
    let x = Int(xy.x)
    let y = Int(xy.y)
    var sum = 0.0
    var squares = 0.0
    var count = 0.0
    var background = 0.0
    var ring = 0.0
    for j in max(0, y - reach)...min(height - 1, y + reach) {
      for i in max(0, x - reach)...min(width - 1, x + reach) {
        let d = length_squared(XY(Double(i), Double(j)) - xy) / (diameter * diameter)
        let pixel = Double(pixels[j * width + i])
        if d <= 0.13 {
          sum += pixel
          squares += pixel * pixel
          count += 1
        } else if (0.4...0.95).contains(d) {
          background += pixel
          ring += 1
        }
      }
    }
    guard count > 0, ring > 0 else { return (0, 0) }
    let mean = sum / count
    let deviation = sqrt(max(0, squares / count - mean * mean))
    let contrast = min(1, max(0, (mean - background / ring) / 60))
    let uniformity = min(1, 20 / max(1, deviation))
    let brightness = min(1, max(0, 1 - (reference - mean - 8) / 45))
    return (mean, contrast * uniformity * brightness)
  }

  // The trigger can lock onto the edge of the ball. Require agreement from
  // four pre-impact frames before moving a zone's physical launch origin.
  static func restingBall(_ rows: [[[Double]]], near address: SIMD2<Double>) -> (
    center: SIMD2<Double>, stable: Bool
  ) {
    let rest = rows.prefix(5).compactMap { frame in
      frame.first { $0.count >= 4 && $0[3] > 0.18 && distance(address, XY($0[0], $0[1])) < 5 }
    }
    func median(_ i: Int) -> Double {
      let sorted = rest.map { $0[i] }.sorted()
      return (sorted[sorted.count / 2] + sorted[(sorted.count - 1) / 2]) / 2
    }
    let center = rest.isEmpty ? address : XY(median(0), median(1))
    let consistent = rest.filter {
      $0[3] >= 0.5 && distance(center, XY($0[0], $0[1])) <= 1
    }
    return (center, consistent.count >= 4)
  }

  // Use a short outward track to locate a possible burst when the change
  // at address corresponds to the club arriving or leaving. This is only a
  // frame proposal. The regular solver must independently fit the burst.
  static func outwardTrack(
    frames: [[UInt8]], candidates: [[[Double]]], address: SIMD2<Double>, diameter: Double
  ) -> [[Double]]? {
    guard (8...128).contains(frames.count), candidates.count == frames.count,
      frames.allSatisfy({ $0.count == width * height }), (2...60).contains(diameter),
      candidates.allSatisfy({ $0.allSatisfy { row in
        row.count >= 4 && row.prefix(4).allSatisfy(\.isFinite)
      } }),
      let path = candidatePath(
        candidates, frames: frames, address: address, size: diameter, ticks: nil,
        locked: true, locating: true)
    else { return nil }
    return path.map(\.row)
  }

  private static func candidatePath(
    _ rows: [[[Double]]], frames: [[UInt8]], address: XY, size: Double, ticks: [Double]?,
    locked: Bool, locating: Bool = false
  ) -> [Dot]? {
    func point(_ p: [Double]) -> XY { XY(p[0], p[1]) }
    // Automatic captures have already checked agreement against the lock.
    // Never shift them again to a single glint in the first burst frames.
    let center = locked ? address : restingBall(rows, near: address).center
    let reference = frames.prefix(locked ? 5 : 1).map {
      appearance($0, at: center, diameter: size, reference: 0).brightness
    }.sorted()[locked ? 2 : 0]
    var paths: [([Dot], Double)] = []
    var still = 0
    for i in 5..<rows.count {
      let frame = rows[i]
      let tick = ticks?[i] ?? Double(i)
      if i >= rows.count - 4,
        frame.contains(where: {
          $0[3] > 0.32 && distance(center, point($0)) < 2.5
        })
      {
        still += 1
      }
      let count = paths.count
      for p in frame {
        let xy = point(p)
        let delta = xy - center
        let r = length(delta)
        guard (0..<Double(width)).contains(xy.x), (0..<Double(height)).contains(xy.y),
          p[2] > 0.4 * size, p[2] < 1.53 * size, p[3] >= 0.18,
          r > max(3, size * 0.52), delta.y < 0.35 * r
        else { continue }
        var history: [Dot] = []
        var weight = 0.0
        for (chain, score) in paths.prefix(count) where score > weight {
          let last = chain[chain.count - 1]
          let previous = last.xy - center
          let gap = tick - last.tick
          let leg = length(previous)
          guard gap <= 3 || (gap == 4 && last.frame == Double(i - 1)),
            leg < r - 0.4, r - leg <= 130 * gap,
            dot(delta, previous) >= 0,
            abs(previous.x * delta.y - previous.y * delta.x) <= 4.25 * r
          else { continue }
          if chain.count > 1 {
            let before = chain[chain.count - 2]
            let change = (xy - last.xy) / gap - (last.xy - before.xy) / (last.tick - before.tick)
            if length(change) > max(6, (r - leg) * 0.38) { continue }
          }
          history = chain
          weight = score
        }
        let errors = p.count == 7 && p.suffix(3).allSatisfy { $0.isFinite && $0 > 0 }
          ? SIMD3<Double>(p.suffix(3)) : nil
        history.append(Dot(frame: Double(i), tick: tick, xy: xy, diameter: p[2],
          confidence: p[3], pixelErrors: errors))
        let quality = appearance(frames[i], at: xy, diameter: p[2], reference: reference).quality
        paths.append((history, weight + (p[3] + 0.25) * (0.15 + 0.85 * quality)))
      }
    }
    guard still < 3 else { return nil }
    // A bright stationary highlight can accrue the highest score by
    // jittering over a long search. Rank eligible trajectories only.
    // Keep the original fixed-burst selection for legacy and foam fits.
    let eligible = paths.lazy.filter { path, _ in
      !locating || (path.count >= 3 && distance(path[0].xy, path[path.count - 1].xy) >= size)
    }
    guard let best = eligible.max(by: { $0.1 < $1.1 })?.0,
      best.count >= 3, locating || best[0].tick <= 9,
      distance(best[0].xy, best[best.count - 1].xy) >= size
    else { return nil }
    return best
  }

  private static func launch(
    _ path: [Dot], start: XYZ, rotation: simd_double3x3, focal: Double, offset: XY, scan: Double,
    centersOnly: Bool
  ) -> [Double] {
    let initial = XY(start.x, start.y) * focal / start.z
    let observed = path.map { ($0.xy + offset + 0.5 - XY(270, 480)) * XY(1, -1) }
    // Upright portrait reverses the direction of the sensor's row scan.
    let times = path.indices.map { path[$0].frame - 240 * scan * observed[$0].x / 540 }
    let end = path.count - 1
    let firstDistance = distance(observed[0], initial)
    let travel = distance(observed[end], initial)
    let rate = (travel - firstDistance) / (times[end] - times[0])
    let frame = min(7.4, max(4.6, times[0] - firstDistance / max(1, rate)))
    let last = max(0.45, times[end] - frame) / 240
    let drift = (observed[end] - initial) / last
    let v = rotation.transpose * XYZ(drift.x, drift.y, 0) * (start.z / focal)
    let guess = Parameters(min(95, max(2, v.x)), 0, min(60, max(-6, v.z)), frame)
    func residual(_ p: Parameters, centersOnly: Bool) -> [Double] {
      let velocity = XYZ(p.x, p.y, p.z)
      let drag = 0.003 * length(velocity)
      var result = [Double](repeating: 0, count: (centersOnly ? 2 : 3) * path.count + 1)
      for i in path.indices {
        let dt = (times[i] - p.w) / 240
        var delta = velocity * (dt * (1 - drag * dt))
        delta.z -= 4.903325 * dt * dt
        let view = start + rotation * delta
        result[2 * i] = focal * view.x / view.z - observed[i].x
        result[2 * i + 1] = focal * view.y / view.z - observed[i].y
        // In the zone the apparent diameter of a blurred ball can bias
        // depth. Estimate velocity from center motion and perspective alone.
        if !centersOnly {
          result[2 * path.count + i] = 0.88 * (2 * radius * focal / view.z - path[i].diameter)
        }
      }
      result[result.count - 1] = 0.045 * p.y
      return result
    }
    // Start from the size-constrained solution. The projected centers alone
    // admit a near-zero depth solution if initialized in the image plane.
    let initialFit = refine(guess) { residual($0, centersOnly: false) }
    let fit = centersOnly ? refine(initialFit) { residual($0, centersOnly: true) } : initialFit
    let errors = residual(fit, centersOnly: centersOnly)
    let confidence = path.reduce(0.0) { $0 + $1.confidence } / Double(path.count)
    return [
      length(XYZ(fit.x, fit.y, fit.z)) / 0.44704,
      atan2(fit.z, hypot(fit.x, fit.y)) * 180 / .pi, atan2(fit.y, fit.x) * 180 / .pi,
      fit.w, errors.reduce(0.0) { $0 + abs($1) } / Double(errors.count),
      Double(path.count), rate, drift.x, drift.y, travel, confidence,
      path[0].diameter, path[end].diameter,
    ]
  }

  // Bounded trust-region fit of velocity and impact time. For soft L1, a residual r
  // contributes r*w to the gradient and w^3 to curvature, w = 1/hypot(1,r/0.65).
  private static let lower = Parameters(0.01, -40, -9, 4.4)
  private static let upper = Parameters(110, 40, 70, 7.6)
  private static func refine(_ guess: Parameters, residual: (Parameters) -> [Double]) -> Parameters
  {
    func cost(_ errors: [Double]) -> Double {
      errors.reduce(0.0) { $0 + 0.65 * (hypot(0.65, $1) - 0.65) }
    }
    var p = guess
    var errors = residual(guess)
    var loss = cost(errors)
    var evaluations = 1
    var limit = 0.0
    var damping = 0.0
    while evaluations < 17 {
      var jacobian = Array(repeating: Parameters.zero, count: errors.count)
      for j in 0..<4 {
        var trial = p
        let increment = sqrt(Double.ulpOfOne) * max(1, abs(p[j]))
        trial[j] +=
          (p[j] < 0 || p[j] + increment > upper[j]) && p[j] - increment >= lower[j]
          ? -increment : increment
        let r = residual(trial)
        for i in errors.indices { jacobian[i][j] = (r[i] - errors[i]) / (trial[j] - p[j]) }
      }
      var gradient = Parameters.zero
      var curvature = simd_double4x4(diagonal: .zero)
      for i in errors.indices {
        let w = 0.65 / hypot(0.65, errors[i])
        let row = jacobian[i]
        gradient += row * (errors[i] * w)
        let weighted = row * (w * w * w)
        for j in 0..<4 { curvature[j] += weighted * row[j] }
      }
      // Scale each dimension by the remaining distance along the descent direction.
      var scale = Parameters(repeating: 1)
      for j in 0..<4 where gradient[j] != 0 {
        scale[j] = sqrt(gradient[j] < 0 ? upper[j] - p[j] : p[j] - lower[j])
      }
      let norm = simd_abs(gradient * scale * scale).max()
      if norm < 1e-8 { break }
      if evaluations == 1 { limit = length(p / scale) }
      for j in 0..<4 {
        curvature[j] *= scale * scale[j]
        curvature[j][j] += abs(gradient[j])
      }
      gradient *= scale
      while evaluations < 17 {
        let delta = trustStep(curvature, gradient, limit: limit, damping: &damping)
        let step = boundedStep(
          delta, at: p, scale: scale, hessian: curvature,
          gradient: gradient, limit: limit, margin: max(0.995, 1 - norm))
        let predicted = -dot(step, gradient + 0.5 * (curvature * step))
        var next = p + scale * step
        for j in 0..<4 {
          next[j] = min(upper[j].nextDown, max(lower[j].nextUp, next[j]))
        }
        let values = residual(next)
        let nextLoss = cost(values)
        evaluations += 1
        let reduction = loss - nextLoss
        let ratio = predicted > 0 ? reduction / predicted : 0
        let done =
          (reduction < 1e-8 * loss && ratio > 0.25)
          || length(step * scale) < 1e-8 * (1e-8 + length(p))
        let previous = limit
        if ratio < 0.25 { limit = 0.25 * length(step) }
        if ratio > 0.75 && length(step) > 0.95 * limit { limit *= 2 }
        guard limit > 0, limit.isFinite else { return p }
        damping *= previous / limit
        if reduction > 0 {
          p = next
          errors = values
          loss = nextLoss
          if done { return p }
          break
        }
        if done { return p }
      }
    }
    return p
  }

  /// Solve the four-variable normal equations. When the free step is too long,
  /// find the positive diagonal shift that places its length on the trust sphere.
  private static func trustStep(
    _ h: simd_double4x4, _ g: Parameters, limit: Double, damping: inout Double
  ) -> Parameters {
    func inverse(_ shift: Double) -> simd_double4x4 {
      (h + simd_double4x4(diagonal: Parameters(repeating: shift))).inverse
    }
    let raw = h.inverse
    let free = raw * (-g)
    let size = length(free)
    if size <= limit {
      damping = 0
      return free
    }
    var lo = size.isFinite ? (size - limit) * size / dot(free, raw * free) : 0
    var hi = length(g) / limit
    for _ in 0..<10 {
      if damping < lo || damping > hi || damping == 0 {
        damping = max(0.001 * hi, sqrt(lo * hi))
      }
      let a = inverse(damping)
      let step = a * (-g)
      let size = length(step)
      let adjustment = (size - limit) * size / dot(step, a * step)
      if size < limit { hi = damping }
      lo = max(lo, damping + adjustment)
      damping += adjustment * size / limit
      if abs(size - limit) < 0.01 * limit { break }
    }
    return normalize(inverse(damping) * (-g)) * limit
  }

  private static func boundedStep(
    _ proposal: Parameters, at p: Parameters, scale: Parameters, hessian h: simd_double4x4,
    gradient g: Parameters, limit: Double, margin: Double
  ) -> Parameters {
    func travel(_ start: Parameters, _ direction: Parameters) -> Parameters {
      let step = direction * scale
      var t = Parameters(repeating: .infinity)
      for i in 0..<4 where step[i] != 0 {
        t[i] = ((step[i] > 0 ? upper[i] : lower[i]) - start[i]) / step[i]
      }
      return t
    }
    let distances = travel(p, proposal)
    let hit = distances.min()
    if hit >= 1 { return proposal }
    // Compare the interior step, the steepest descent step, and a bounce off
    // the first parameter bound. Search each segment's quadratic minimum.
    let boundary = hit * proposal
    var best = boundary * margin
    func loss(_ q: Parameters) -> Double { dot(q, g + 0.5 * (h * q)) }
    func consider(_ origin: Parameters, _ d: Parameters, _ lo: Double, _ hi: Double) {
      guard hi >= lo else { return }
      let minimum = -dot(d, g + h * origin) / dot(d, h * d)
      let candidate = origin + d * max(lo, min(hi, minimum))
      if loss(candidate) < loss(best) { best = candidate }
    }
    let stride = travel(p, -g).min()
    let radius = limit / length(g)
    consider(.zero, -g, 0, stride < radius ? stride * margin : radius)
    var bounce = proposal
    for i in 0..<4 where distances[i] == hit { bounce[i] *= -1 }
    let a = dot(bounce, bounce)
    let b = dot(boundary, bounce)
    let c = dot(boundary, boundary) - limit * limit
    let edge = (sqrt(max(0, b * b - a * c)) - b) / a
    let next = travel(p + boundary * scale, bounce).min()
    if min(edge, next) > 0 {
      consider(
        boundary, bounce, (1 - margin) * hit / min(edge, next), next <= edge ? next * margin : edge)
    }
    return best
  }

  // Motion silhouette over frames 2...9, with the two middle samples of the four
  // reference frames averaged and truncated to match the uint8 background.
  private static func silhouette(_ frames: [[UInt8]], address: XY, diameter d: Double) -> [Double] {
    let top = max(0, Int(address.y - 5 * d))
    let base = min(height, Int(address.y + 2.8 * d))
    let first = top * width
    let count = (base - top) * width
    let x = Int(address.x.rounded(.toNearestOrEven))
    let y = Int((address.y - Double(top)).rounded(.toNearestOrEven))
    let erase = max(2, Int((d * 0.55).rounded(.toNearestOrEven)))
    var background = [UInt8](repeating: 0, count: count)
    for i in background.indices {
      let j = first + i
      let a = Int(frames[0][j])
      let b = Int(frames[1][j])
      let c = Int(frames[14][j])
      let e = Int(frames[15][j])
      background[i] = UInt8((a + b + c + e - min(a, b, c, e) - max(a, b, c, e)) / 2)
    }
    var out: [Double] = []
    for frame in frames[2...9] {
      var mask = [Bool](repeating: false, count: count)
      for i in mask.indices {
        mask[i] = abs(Int(frame[first + i]) - Int(background[i])) > 27
      }
      // A 3x3 opening. Only test in-bounds pixels at the crop edges.
      var opened = [Bool](repeating: false, count: count)
      for i in mask.indices where mask[i] {
        let u = i % width
        let v = i / width
        let cols = max(0, u - 1)...min(width - 1, u + 1)
        let rows = max(0, v - 1)...min(base - top - 1, v + 1)
        guard rows.allSatisfy({ row in cols.allSatisfy { mask[row * width + $0] } }) else {
          continue
        }
        for row in rows {
          for col in cols { opened[row * width + col] = true }
        }
      }
      for v in max(0, y - erase)...min(base - top - 1, y + erase) {
        for u in max(0, x - erase)...min(width - 1, x + erase)
        where (v - y) * (v - y) + (u - x) * (u - x) <= erase * erase {
          opened[v * width + u] = false
        }
      }
      let blob = largestBlob(&opened, rows: base - top)
      guard let last = blob.max() else {
        out += [Double](repeating: 0, count: 10)
        continue
      }
      let edge = Double(last / width) - 1.45 * d
      var total = XY.zero
      var squares = XY.zero
      var product = 0.0
      var n = 0.0
      var intensity = 0
      var left = Double.infinity
      var right = -Double.infinity
      var bottom = -Double.infinity
      for i in blob {
        intensity += Int(frame[first + i])
        guard Double(i / width) > edge else { continue }
        let point = (XY(Double(i % width), Double(i / width + top)) - address) / d
        total += point
        squares += point * point
        product += point.x * point.y
        left = min(left, point.x)
        right = max(right, point.x)
        bottom = max(bottom, point.y)
        n += 1
      }
      let mean = total / n
      let variance = squares / n - mean * mean
      out += [
        mean.x, mean.y, sqrt(max(0, variance.x)), sqrt(max(0, variance.y)),
        product / n - mean.x * mean.y, left, right, bottom, n / (d * d),
        Double(intensity) / Double(blob.count) / 255,
      ]
    }
    return out
  }

  private static func largestBlob(_ pixels: inout [Bool], rows: Int) -> [Int] {
    // OpenCV labels 8-connected components in 2 × 2 block order. If areas tie,
    // the component touching the earliest block wins, even on its lower row.
    func firstBlock(_ blob: [Int]) -> Int {
      blob.reduce(Int.max) { min($0, ($1 / width / 2) * width + ($1 % width) / 2) }
    }
    var best: [Int] = []
    for seed in pixels.indices where pixels[seed] {
      var blob = [seed]
      var cursor = 0
      pixels[seed] = false
      while cursor < blob.count {
        let x = blob[cursor] % width
        let y = blob[cursor] / width
        cursor += 1
        for v in max(0, y - 1)...min(rows - 1, y + 1) {
          for u in max(0, x - 1)...min(width - 1, x + 1) where pixels[v * width + u] {
            pixels[v * width + u] = false
            blob.append(v * width + u)
          }
        }
      }
      if blob.count > best.count
        || (blob.count == best.count && firstBlock(blob) < firstBlock(best))
      {
        best = blob
      }
    }
    return best
  }
}

/// Read the numeric arrays written by vision.portrait_export. All training and
/// Apple inference targets use little-endian scalars. No model objects are decoded.
private struct PortraitForest {
  enum Failure: Error { case invalidModel }
  struct TreeSet {
    let roots: [Int]
    let start, count, stride: Int
  }
  let clubs: [String: [Double]]
  let blend: [Double]
  let trees: [TreeSet]
  let data: Data

  private static let directory: URL = {
    var directory = Bundle.main.bundleURL.appendingPathComponent("Portrait")
    if let resources = Bundle.main.resourceURL {
      directory = resources.appendingPathComponent("Portrait")
    }
    #if os(macOS)
      if let override = ProcessInfo.processInfo.environment["DIMPLE_PORTRAIT_DIR"] {
        directory = URL(fileURLWithPath: override)
      }
    #endif
    return directory
  }()
  static let hasZone = FileManager.default.fileExists(
    atPath: directory.appendingPathComponent("PortraitZone.bin").path)

  static let hasResidual = FileManager.default.fileExists(
    atPath: directory.appendingPathComponent("PortraitResidual.bin").path)

  init(_ file: String, residual: Bool = false) throws {
    let bytes = try Data(
      contentsOf: Self.directory.appendingPathComponent(file),
      options: .mappedIfSafe)
    guard bytes.prefix(8) == Data((residual ? "DTPR0001" : "DTPS0001").utf8) else {
      throw Failure.invalidModel
    }
    var table: [String: [Double]] = [:]
    var sets: [TreeSet] = []
    var mix: [Double] = []
    try bytes.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
      var cursor = 8
      func advance(_ count: Int) throws -> Int {
        guard count >= 0, count <= buffer.count - cursor else { throw Failure.invalidModel }
        defer { cursor += count }
        return cursor
      }
      func integer() throws -> Int {
        Int(buffer.loadUnaligned(fromByteOffset: try advance(4), as: UInt32.self))
      }
      func number() throws -> Double {
        let d = buffer.loadUnaligned(fromByteOffset: try advance(8), as: Double.self)
        guard d.isFinite else { throw Failure.invalidModel }
        return d
      }
      if residual {
        let limits = [12.0, 5, 3, 12, 7, 6, 5, 5, 8, 8, 1800, 15]
        for limit in limits {
          let bound = try number()
          guard (0...limit).contains(bound) else { throw Failure.invalidModel }
          mix.append(bound)
        }
      } else {
        mix = try [number(), number(), number()]
        let clubCount = try integer()
        guard mix.allSatisfy({ (0...1).contains($0) }), (1...256).contains(clubCount)
        else { throw Failure.invalidModel }
        for _ in 0..<clubCount {
          let start = try advance(8)
          let name = String(decoding: buffer[start..<cursor].prefix { $0 != 0 }, as: UTF8.self)
          guard !name.isEmpty, table[name] == nil else { throw Failure.invalidModel }
          table[name] = try [number(), number(), number()]
        }
      }
      for i in 0..<12 {
        let count = try integer()
        let nodes = try integer()
        let stride = i == 11 && !residual ? 24 : 16
        guard (1...4096).contains(count), nodes >= count else { throw Failure.invalidModel }
        let roots = try (0..<count).map { _ in try integer() }
        guard roots.first == 0, roots.last! < nodes,
          zip(roots, roots.dropFirst()).allSatisfy({ $0 < $1 })
        else { throw Failure.invalidModel }
        let start = try advance(nodes * stride)
        sets.append(TreeSet(roots: roots, start: start, count: nodes, stride: stride))
      }
      guard cursor == buffer.count else { throw Failure.invalidModel }
    }
    clubs = table
    trees = sets
    blend = mix
    data = bytes
  }

  private func evaluate(_ index: Int, _ x: [Float], _ buffer: UnsafeRawBufferPointer) throws
    -> SIMD2<Double>
  {
    let forest = trees[index]
    var total = SIMD2<Double>.zero
    for (tree, root) in forest.roots.enumerated() {
      var node = root
      let end = tree + 1 < forest.roots.count ? forest.roots[tree + 1] : forest.count
      for depth in 0...14 {
        guard node >= root, node < end else { throw Failure.invalidModel }
        let at = forest.start + node * forest.stride
        let feature = Int(buffer.loadUnaligned(fromByteOffset: at, as: Int32.self))
        let value = buffer.loadUnaligned(fromByteOffset: at + 8, as: Double.self)
        guard value.isFinite else { throw Failure.invalidModel }
        if feature == -1 {
          total.x += value
          if forest.stride == 24 {
            total.y += buffer.loadUnaligned(fromByteOffset: at + 16, as: Double.self)
          }
          break
        }
        guard depth < 14, x.indices.contains(feature) else { throw Failure.invalidModel }
        node =
          Double(x[feature]) > value
          ? Int(buffer.loadUnaligned(fromByteOffset: at + 4, as: Int32.self)) : node + 1
      }
    }
    return total / Double(forest.roots.count)
  }

  // Inputs: 12 base predictions, 19 camera fit features, nine station
  // fields, eight alternate fit features and 80 silhouette measurements.
  func correct(_ station: [Double]) throws -> [Double] {
    guard station.count == 128, blend.count == 12, station.allSatisfy(\.isFinite)
    else { throw Failure.invalidModel }
    var x = station.map(Float.init)
    if station[39] > 0 {
      for i in 48..<128 { x[i] = 0 }
    }
    var values = Array(station.prefix(12))
    try data.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
      for i in 0..<12 where blend[i] > 0 {
        let delta = try evaluate(i, x, buffer).x
        guard delta.isFinite else { throw Failure.invalidModel }
        values[i] += max(-blend[i], min(blend[i], delta))
      }
    }
    guard values[0] > 0, values[0] <= 300, values[1] > 0, values[1] < 90,
      abs(values[2]) < 45, values[3] > 0, (0...30000).contains(values[10])
    else { return Array(station.prefix(12)) }
    values[11] = atan2(sin(values[11] * .pi / 180), cos(values[11] * .pi / 180)) * 180 / .pi
    return values
  }

  func predict(_ features: [Double], geometricLaunch: Bool) throws -> [Double] {
    try data.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
      let x = features.map(Float.init)
      var head = try (0..<10).map { try evaluate($0, x, buffer).x }
      for i in 0..<3 {
        let weight = geometricLaunch && i < 2 ? 0 : blend[i]
        head[i] = features[i] + weight * (head[i] - features[i])
      }
      // The spin regressors consume estimates of delivery and contact only.
      let ball = head[0]
      let launch = head[1]
      let direction = head[2]
      let speed = head[3]
      let dynamic = head[4]
      let path = head[5]
      let face = head[6]
      let attack = head[7]
      let loft = dynamic - attack
      let angle = face - path
      let contact = [
        ball, launch, direction, features[13], ball * sin(launch * .pi / 180),
        speed, dynamic, path, face, attack, head[8], head[9], loft, angle,
        speed * sin(loft * .pi / 180), speed * sin(angle * .pi / 180),
        ball / max(speed, 1), launch - dynamic, direction - face,
      ].map(Float.init)
      let rate = try evaluate(10, contact, buffer).x
      let axis = try evaluate(11, contact, buffer)
      return head + [rate, atan2(axis.x, axis.y) * 180 / .pi]
    }
  }
}
