import Foundation

/// Optical evidence only. Assume a conventional transverse spin axis, constant
/// over this short flight. Featureless, poorly sampled or ambiguous shots abstain.
struct StrikeRotation {
  let rpm, axisDeg: Double

  private typealias V = SIMD3<Double>
  private static func dot(_ a: V, _ b: V) -> Double { (a * b).sum() }
  private static func cross(_ a: V, _ b: V) -> V {
    V(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
  }

  private struct View {
    let time: Double
    let tick: Int
    let marks: [V]
  }

  /// Isolate compact dark marks on a bright ball. Back-project their weighted
  /// centers onto the near surface of a unit sphere. The camera ray changes
  /// substantially as the ball travels across the sensor.
  private static func marks(
    _ point: StrikeSample, _ frame: StrikeCapture.Frame, _ burst: StrikeCapture,
    right: V, down: V, forward: V, focal: Double, driftPerRow: SIMD2<Double>
  ) -> [V] {
    let scale = burst.hasNativeLead ? 2 : 1
    let width = burst.width * scale, height = burst.height * scale
    let factor = Double(scale)
    let focal = focal * factor
    let sample = StrikeSample(x: (point.x + 0.5) * factor - 0.5, y: (point.y + 0.5) * factor - 0.5,
      diameter: point.diameter * factor, time: point.time)
    let r = sample.diameter / 2
    guard let values = scale == 2 ? frame.nativeLuma : frame.pixels,
      values.count == width * height, (7...42).contains(r / factor),
      sample.x >= r, sample.y >= r, sample.x + r < Double(width), sample.y + r < Double(height)
    else { return [] }
    let u = (sample.x - Double(width - 1) / 2) / focal
    let v = (sample.y - Double(height - 1) / 2) / focal
    let view = forward + u * right + v * down
    let norm = sqrt(dot(view, view))
    let radius = r / sqrt(norm)
    let half = Int(ceil(r)) + 1
    let size = 2 * half + 1
    let ox = Int(sample.x) - half
    let oy = Int(sample.y) - half
    var pixels = [UInt8](repeating: 255, count: size * size)
    var levels = [UInt8]()
    values.withUnsafeBytes { (data: UnsafeRawBufferPointer) in
      for y in 1..<(size - 1) {
        for x in 1..<(size - 1) {
          let dx = Double(ox + x) - sample.x
          let dy = Double(oy + y) - sample.y
          guard dx * dx + dy * dy < 0.92 * r * r else { continue }
          let value = data[(oy + y) * width + ox + x]
          pixels[y * size + x] = value
          levels.append(value)
        }
      }
    }
    guard !levels.isEmpty else { return [] }
    levels.sort()
    let white = Double(levels[levels.count / 2])
    guard white >= 125 else { return [] }
    let threshold = white - max(25, 0.16 * white)
    var normals = [V]()
    for i in pixels.indices where Double(pixels[i]) < threshold {
      var todo = [i]
      var mass = 0.0
      var x = 0.0
      var y = 0.0
      var count = 0
      while let j = todo.popLast() {
        let weight = threshold - Double(pixels[j])
        if weight <= 0 { continue }
        pixels[j] = 255
        count += 1
        mass += weight
        x += weight * Double(ox + j % size)
        y += weight * Double(oy + j / size)
        todo.append(contentsOf: [j - size, j + size, j - 1, j + 1])
      }
      guard count >= 2, Double(count) < 0.34 * r * r, mass >= 45 else { continue }
      // A stationary sphere is sampled at different row times too, but only
      // a translating ball has this large shear relative to its center.
      let raw = SIMD2(x / mass - sample.x, y / mass - sample.y)
      let offset = raw - driftPerRow * raw.y
      let delta = right * offset.x + down * offset.y
      let plane = delta / radius
      let ray = view + delta / focal
      let b = dot(plane, ray)
      let a = dot(ray, ray)
      let disc = b * b - a * (dot(plane, plane) - 1)
      guard disc > 0 else { continue }
      let normal = plane - ray * ((b + sqrt(disc)) / a)
      // Near the limb, a fraction of a pixel can imply a large angle.
      if dot(normal, view) < -0.48 * norm { normals.append(normal) }
    }
    return normals.count <= 8 ? normals : []
  }

  private struct Evidence {
    var score = 0.0
    var seen: UInt64 = 0
    var frames = 0
    var lags = 0
    var low = 1.0, high = -1.0
  }

  /// A proposed rotation must carry several independent spots onto visible
  /// marks over different time intervals. A mark can vote once per frame pair.
  private static func evidence(_ views: [View], axis: V, rpm: Double) -> Evidence {
    var result = Evidence()
    for i in views.indices {
      for j in (i + 1)..<views.count {
        let angle = (views[j].time - views[i].time) * rpm * .pi / 30
        let c = cos(angle)
        let s = sin(angle)
        var used = 0
        for (k, normal) in views[i].marks.enumerated() {
          let latitude = dot(normal, axis)
          let rotated = c * normal + s * cross(axis, normal) + ((1 - c) * latitude) * axis
          var best = 0.15 * 0.15
          var index = -1
          for (m, other) in views[j].marks.enumerated() where used & (1 << m) == 0 {
            let d = rotated - other
            let error = dot(d, d)
            if error < best {
              index = m
              best = error
            }
          }
          guard index >= 0 else { continue }
          used |= 1 << index
          let weight = 1 - best / (0.15 * 0.15)
          result.score += weight * weight
          if weight >= 0.5 {
            result.lags |= 1 << (views[j].tick - views[i].tick)
            result.frames |= (1 << i) | (1 << j)
            result.seen |= (1 << (8 * i + k)) | (1 << (8 * j + index))
            result.low = min(result.low, latitude)
            result.high = max(result.high, latitude)
          }
        }
      }
    }
    return result
  }

  /// The network judges an existing peak. It cannot invent an RPM or axis.
  /// The original rule remains sufficient, including with no model installed.
  private struct Match {
    let fit: StrikeRotation
    let support: Evidence
    let count, views: Int
    let period, turns, best, rival, alternateRate, residual: Double

    var supported: Bool {
      fit.rpm >= 600 && fit.rpm < 0.47 * period && abs(fit.axisDeg) <= 60
        && support.frames.nonzeroBitCount >= 4 && support.seen.nonzeroBitCount >= max(8, count / 2)
        && support.lags.nonzeroBitCount >= 2 && turns >= 1
    }

    var adjacent: Bool { support.lags & 2 != 0 }
    var spread: Double { support.high - support.low }

    var original: Bool {
      supported && adjacent && spread > 0.24 && support.score >= max(5, 0.33 * Double(count))
        && rival <= 0.72 * best
    }

    // If rapid rotation hides all adjacent matches, four distinct intervals
    // over seven frame steps cannot all be multiples of the same larger lag.
    // Never promote a short arc or a competing rate close to the main peak.
    var eligible: Bool {
      supported && support.score >= 4 && spread > 0.45
        && (adjacent || (support.lags.nonzeroBitCount >= 4 && turns * period / fit.rpm < 7.5))
        && rival < 0.96 * best && alternateRate < 0.8 * best
    }

    // The same candidate diagnostics and scaling as rust/vision/src/strike/optical.rs.
    var diagnostics: [Double] {
      [
        fit.rpm, fit.axisDeg, original ? 1 : 0,
        support.score, best, Double(count), Double(support.frames.nonzeroBitCount),
        Double(support.seen.nonzeroBitCount), spread, Double(support.lags.nonzeroBitCount),
        adjacent ? 1 : 0, turns, rival / best, alternateRate / best, Double(views),
        period, residual,
      ]
    }

    var inputs: [Float] {
      [
        abs(fit.axisDeg) / 45, support.score / Double(count), best / support.score,
        Double(count) / 32, Double(support.frames.nonzeroBitCount) / Double(views),
        Double(support.seen.nonzeroBitCount) / Double(count), spread,
        Double(support.lags.nonzeroBitCount) / 7, adjacent ? 1 : 0,
        turns / 3, rival / best, alternateRate / best, residual,
      ].map(Float.init)
    }
  }

  private static let gate = StrikeNetwork.load("optical")

  static func measure(_ burst: StrikeCapture, launch: StrikeLaunch) -> StrikeRotation? {
    measure(burst, launch: launch, network: gate)
  }

  static func measure(
    _ burst: StrikeCapture, launch: StrikeLaunch, network: StrikeNetwork?
  ) -> StrikeRotation? {
    guard let match = match(burst, launch: launch) else { return nil }
    if match.original { return match.fit }
    guard match.eligible, let network, network.side == 0, network.outputs == 1,
      let confidence = network.predict(match.inputs)?.first, (0.75...1).contains(confidence)
    else { return nil }
    return match.fit
  }

  #if STRIKE_TRAINING
    static func features(_ burst: StrikeCapture, launch: StrikeLaunch) -> [Double]? {
      match(burst, launch: launch)?.diagnostics
    }
  #endif

  private static func match(_ burst: StrikeCapture, launch: StrikeLaunch) -> Match? {
    let samples = Array(burst.samples.dropFirst().prefix(8))
    guard samples.count >= 4, (16...4096).contains(burst.width), (16...4096).contains(burst.height),
      abs(burst.direction) == 1, abs(burst.roll) <= 1.5,
      (30...110).contains(burst.fov), (45...75).contains(burst.tilt),
      launch.elevationDeg.isFinite, launch.azimuthDeg.isFinite
    else { return nil }
    let gaps = zip(samples, samples.dropFirst()).map { $1.time - $0.time }
    let singles = gaps.filter { (0.0038...0.0046).contains($0) }
    guard singles.count >= 2,
      gaps.allSatisfy({ (0.0038...0.0046).contains($0) || (0.0076...0.0092).contains($0) })
    else { return nil }
    let row = burst.assumedReadoutSeconds / Double(burst.height)
    let times = samples.map { $0.time + ($0.y - Double(burst.height - 1) / 2) * row }
    guard times[0] > launch.impactSeconds, zip(times, times.dropFirst()).allSatisfy({ $1 > $0 })
    else {
      return nil
    }
    let degrees = Double.pi / 180
    let tilt = burst.tilt * degrees
    let roll = burst.roll * degrees
    let d = burst.direction
    let horizontal = V(d, 0, 0)
    let vertical = V(0, d * sin(tilt), -cos(tilt))
    let lens = V(0, -d * cos(tilt), -sin(tilt))
    let focal = Double(burst.width) / (2 * tan(burst.fov * degrees / 2))
    var views = [View]()
    var tick = 0
    for (i, sample) in samples.enumerated() {
      if i > 0 { tick += gaps[i - 1] > 0.006 ? 2 : 1 }
      let a = max(0, i - 1)
      let b = min(samples.count - 1, i + 1)
      let drift =
        SIMD2(samples[b].x - samples[a].x, samples[b].y - samples[a].y)
        * (row / (times[b] - times[a]))
      guard let frame = burst.frames.first(where: { $0.time == sample.time }) else { return nil }
      let spots = marks(
        sample, frame, burst, right: cos(roll) * horizontal - sin(roll) * vertical,
        down: sin(roll) * horizontal + cos(roll) * vertical, forward: lens, focal: focal,
        driftPerRow: drift)
      if !spots.isEmpty { views.append(View(time: times[i], tick: tick, marks: spots)) }
    }
    let count = views.reduce(0) { $0 + $1.marks.count }
    guard views.count >= 4, count >= 8 else { return nil }
    let yaw = launch.azimuthDeg * degrees
    let pitch = launch.elevationDeg * degrees
    let right = V(-sin(yaw), cos(yaw), 0)
    let flight = V(cos(yaw) * cos(pitch), sin(yaw) * cos(pitch), sin(pitch))
    let up = cross(flight, right)
    func axis(_ angle: Double) -> V {
      // In forward/right/up coordinates, axis × velocity gives positive
      // vertical lift at zero and rightward force at positive tilt.
      up * sin(angle * degrees) - right * cos(angle * degrees)
    }

    // Search one full sampling period, including zero and reverse-rotation
    // aliases. Only report conventional backspin below the half-turn limit.
    let period = 60 / singles.sorted()[singles.count / 2]
    var trials = [(rotation: StrikeRotation, score: Double)]()
    for tilt in stride(from: -90.0, through: 90.0, by: 3.0) {
      let normal = axis(tilt)
      for rpm in stride(from: 0.0, through: period, by: 100.0) {
        let e = evidence(views, axis: normal, rpm: rpm)
        trials.append((StrikeRotation(rpm: rpm, axisDeg: tilt), e.score))
      }
    }
    guard let best = trials.max(by: { $0.score < $1.score }), best.score >= 4 else { return nil }
    var fit = best.rotation
    var support = Evidence()
    for i in -6...6 {
      let tilt = best.rotation.axisDeg + 0.5 * Double(i)
      let normal = axis(tilt)
      for j in -10...10 {
        let rpm = best.rotation.rpm + Double(j) * 10
        let e = evidence(views, axis: normal, rpm: rpm)
        if e.score > support.score {
          fit = StrikeRotation(rpm: rpm, axisDeg: tilt)
          support = e
        }
      }
    }
    guard support.frames.nonzeroBitCount >= 2 else { return nil }
    let first = support.frames.trailingZeroBitCount
    let last = Int.bitWidth - 1 - support.frames.leadingZeroBitCount
    let turns = fit.rpm * (views[last].time - views[first].time) / 60
    var rival = 0.0
    var otherRate = 0.0
    for trial in trials {
      let diff = abs(trial.rotation.rpm - fit.rpm)
      if diff > 300 || abs(trial.rotation.axisDeg - fit.axisDeg) > 10 {
        rival = max(rival, trial.score)
      }
      if diff > 700 { otherRate = max(otherRate, trial.score) }
    }
    return Match(
      fit: fit, support: support, count: count, views: views.count, period: period, turns: turns,
      best: best.score, rival: rival, alternateRate: otherRate, residual: launch.medianPixelError)
  }
}
