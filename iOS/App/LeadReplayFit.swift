import Foundation
import simd

/// A Lead Main replay is fitted once, before the native luma planes are released.
/// Coordinates refer to centers on the 960 grid (sensor pixel = 2p + 0.5).
/// The per-frame speeds are tangents at supported observations, never a
/// repetition of the launch or delivery speed on unobserved frames.
struct LeadReplayFit: Codable {
  struct Frame: Codable {
    let time: Double
    var head: Pixel?
    var shaftTop, shaftBottom: Pixel?
    var shaftDegrees, clubMPH, ballMPH: Double?
  }

  let shotID: UUID
  let frames: [Frame]
  let impactSeconds, clubMPH, attackDegrees, pathDegrees: Double?
  let faceFit: LeadFaceFit?

  /// A native shaft can be visible when no ball detector was packaged. Allow
  /// only its measured projection in that case, with no flight or ball samples.
  /// Do not relax LiveBall3D.verifiedSpace or invent a model fingerprint.
  static func replaySpace(_ live: LiveBall3D, id: UUID, mount: StereoCalibration?) -> SwingSpace? {
    guard live.model == LiveBall3D.mainVersion, live.position == .lead,
      live.shotID == id, let check = live.addressCheck else { return nil }
    if let verified = live.verifiedSpace(for: id, at: .lead, mount: mount) { return verified }
    guard live.weightsSHA256 == nil, live.leadOptics == nil, live.clubObservations == nil,
      live.observations.isEmpty, live.airborne == nil, live.issue != nil,
      let space = live.space, let forward = space.forward,
      (100...4000).contains(space.fx), (100...4000).contains(space.fy),
      abs(simd_length(forward) - 1) < 1e-5, abs(simd_length(space.up) - 1) < 1e-5,
      abs(simd_dot(space.up, forward)) < 1e-5, (0.1...2.5).contains(space.height),
      abs(space.radius - radius) < 1e-6,
      abs(simd_dot(space.up, space.origin) + space.height) < 1e-5,
      let ball = space.project(space.rest), ball.distance(check.fitted) < 0.01,
      (0..<960).contains(ball.x), (0..<540).contains(ball.y),
      (5...80).contains(check.fittedDiameter),
      abs(check.fittedDiameter - check.expectedDiameter) <= max(2, 0.24 * check.expectedDiameter),
      check.fitted.distance(check.raw) <= max(2, 0.2 * check.expectedDiameter)
    else { return nil }
    if let trial = live.trialID {
      guard let mount, trial == mount.trial.id, mount.position == .lead,
        let original = SwingSpace.verified(mount), original.up == space.up,
        original.height == space.height, original.fx == space.fx, original.fy == space.fy,
        original.cx == space.cx, original.cy == space.cy else { return nil }
    } else {
      guard live.calibration == "Manual", mount?.heightMeters == nil,
        space.fx == space.fy, space.cx == 479.5, space.cy == 269.5 else { return nil }
    }
    return space
  }

  init?(burst: StrikeCapture, head: [StrikeSample], shotID: UUID? = nil) {
    let id = shotID ?? burst.id
    let times = burst.frames.map(\.time)
    guard burst.hasNativeLead, burst.width == 960, burst.height == 540,
      let lens = burst.leadOptics, lens.width == 1920, lens.height == 1080, lens.fps == 240,
      let live = burst.live3D, live.model == LiveBall3D.mainVersion, live.position == .lead,
      live.shotID == id, times.count >= 7, times.allSatisfy(\.isFinite),
      zip(times, times.dropFirst()).allSatisfy({ $1 > $0 }),
      let rest = burst.samples.first, times.indices.contains(burst.departure), burst.departure > 0,
      rest.time == times[burst.departure - 1], abs(live.event - times[burst.departure]) < 0.0002,
      let check = live.addressCheck, (5...80).contains(check.fittedDiameter),
      abs(check.expectedDiameter - check.fittedDiameter) <= max(2, 0.24 * check.expectedDiameter),
      check.fitted.distance(check.raw) <= max(2, 0.2 * check.expectedDiameter),
      check.raw.distance(Pixel(rest.x, rest.y)) < 0.01,
      let space = Self.replaySpace(live, id: id, mount: burst.stereo),
      let origin = space.project(space.origin), let forward = space.forward,
      let next = space.project(space.origin + 0.10 * forward),
      origin.distance(next) > 1, let projected = space.project(space.rest),
      projected.distance(check.fitted) < 0.01
    else { return nil }
    self.shotID = id
    var series = times.map { Frame(time: $0) }
    let samples = live.replaySamples(live.observations, times: times)
    let d = check.fittedDiameter
    let contact = live.launch?.impactSeconds ?? Self.intercept(
      live: live, rest: check.fitted, diameter: d, samples: samples)
    impactSeconds = contact
    for point in head where (0..<960).contains(point.x) && (0..<540).contains(point.y) {
      guard let i = times.firstIndex(of: point.time), abs(point.time - live.event) < 0.04 else { continue }
      series[i].head = Pixel(point.x, point.y)
    }
    if head.isEmpty {
      for (i, point) in Self.approach(burst, address: check.fitted, d: d) { series[i].head = point }
    }
    // If glare washes out the body, look for lower-contrast motion against
    // both the background and the preceding exposure. Require a matching
    // shaft track and an approach to the ball before accepting those pixels.
    let faint = !series.contains(where: { $0.head != nil })
    if faint {
      for (i, point) in Self.approach(burst, address: check.fitted, d: d, faint: true) {
        series[i].head = point
      }
    }
    let approach = series
    var masks = times.map { $0 < live.event ? check.fitted : nil }
    for p in samples {
      if let i = times.firstIndex(of: p.time) { masks[i] = Pixel(p.x, p.y) }
    }
    Self.extend(&series, burst: burst, masks: masks, address: check.fitted, diameter: d)
    LeadShaft.follow(&series, burst: burst, masks: masks, diameter: d,
      target: SIMD2(next.x - origin.x, next.y - origin.y))
    if faint {
      let near = series.contains { row in
        guard let p = row.head, abs(row.time - live.event) < 0.009 else { return false }
        return p.distance(check.fitted) < 2.5 * d
      }
      let confirmed = series.prefix(burst.departure).filter { $0.head != nil && $0.shaftDegrees != nil }
      if !near || confirmed.count < 3 { series = times.map { Frame(time: $0) } }
    }
    // Preserve the independent pre-contact estimate even when flight fails.
    let club = series.contains(where: { $0.head != nil }) ? contact.flatMap {
      LeadApproach.fit(frames: approach, space: space, impact: $0, readout: live.readout)
    } : nil
    clubMPH = club?.mph
    attackDegrees = club?.attack
    pathDegrees = club?.path
    if let club {
      for (i, speed) in club.samples { series[i].clubMPH = speed }
    }
    if live.launch != nil, let flight = live.airborne {
      // Use exactly the gravity law from AirborneTrack, and only its inliers.
      for p in flight.points {
        let pts = live.event + p.time - live.readout * ((p.pixel.y + 0.5) / 540 - 0.5)
        let elapsed = p.time - flight.impactTime
        guard elapsed > 0, let i = times.firstIndex(where: { abs($0 - pts) < 0.0002 }) else { continue }
        let velocity = flight.velocity - (9.80665 * elapsed) * space.up
        let mph = simd_length(velocity) / 0.44704
        if (0.1...245).contains(mph) { series[i].ballMPH = mph }
      }
    }
    frames = series
    let observed = series.compactMap { frame in
      frame.head.map { StrikeSample(x: $0.x, y: $0.y, diameter: d, time: frame.time) }
    }
    faceFit = LeadFaceFit.measure(burst: burst, head: observed, impactSeconds: contact)
  }

  /// Early measured ball centers can still time the approach when a longer
  /// single flight fails. A trigger alone never supplies contact or velocity.
  private static func intercept(live: LiveBall3D, rest: Pixel, diameter: Double,
    samples: [StrikeSample]) -> Double? {
    let first = samples.filter { $0.time >= live.event && $0.time - live.event <= 0.014 }
    guard first.count >= 2 else { return nil }
    let a = first[0], b = first[1]
    let t = a.time + live.readout * ((a.y + 0.5) / 540 - 0.5)
    let dt = b.time + live.readout * ((b.y + 0.5) / 540 - 0.5) - t
    let delta = SIMD2(b.x - a.x, b.y - a.y), start = SIMD2(a.x - rest.x, a.y - rest.y)
    guard (0.002...0.009).contains(dt), simd_length(delta) > 0.35 * diameter else { return nil }
    let u = simd_dot(start, delta) / simd_length_squared(delta)
    let time = t - u * dt
    guard u >= 0, simd_length(start - u * delta) < diameter * 0.45,
      (-0.011...0.003).contains(time - live.event) else { return nil }
    return time
  }

  /// Main may lack a sustained leading edge, especially during glare or
  /// partial occlusion. Search for the moving body near the resting ball.
  /// The resulting centers are used for review only, never to authorize
  /// a capture, rescue a flight or relax the setup constraints.
  private static func approach(_ burst: StrikeCapture, address: Pixel, d: Double,
    faint: Bool = false) -> [(Int, Pixel)] {
    let zero = burst.departure
    guard zero >= 5, abs(burst.direction) == 1, let background = burst.frames.first?.nativeLuma else {
      return []
    }
    let x0 = burst.direction > 0 ? 0 : max(0, Int(address.x - 2 * d))
    let x1 = burst.direction > 0 ? min(960, Int(address.x + 2 * d)) : 960
    let y0 = max(0, Int(address.y - 6 * d)), y1 = min(540, Int(address.y + 4 * d))
    let w = (x1 - x0) / 2, h = (y1 - y0) / 2
    let rx = max(2, Int(0.39 * d)), ry = max(2, Int(0.29 * d))
    guard w > 2 * rx + 1, h > 2 * ry + 1 else { return [] }
    let threshold = faint ? 10 : 17
    let contrast = faint ? 30.0 : 36.0
    let minSupport = faint ? 0.06 : 0.16
    var found = [(Int, Pixel)]()
    for i in stride(from: zero - 2, through: max(2, zero - 7), by: -1) {
      guard let image = burst.frames[i].nativeLuma, let prior = burst.frames[i-1].nativeLuma else { break }
      if faint && burst.frames[i].time - burst.frames[i-1].time > 0.0054 { break }
      let previous = found.last
      if let previous, previous.0 - i > 2 { break }
      // A sparse native stencil evaluates motion and local smoothness.
      // Integrate that evidence over a head-sized support area.
      var integral = [Double](repeating: 0, count: w * h)
      background.withUnsafeBytes { (base: UnsafeRawBufferPointer) in
        image.withUnsafeBytes { (current: UnsafeRawBufferPointer) in
          for y in 1..<h {
            var total = 0.0
            let row = (2 * y0 + 4 * y) * 1920
            for x in 1..<w {
              let k = row + 2 * x0 + 4 * x
              let diff = abs(Int(current[k]) - Int(base[k]))
              if diff > threshold && (!faint || abs(Int(current[k]) - Int(prior[prior.startIndex + k])) > 8) {
                let point = Pixel(Double(x0 + 2 * x), Double(y0 + 2 * y))
                if point.distance(address) >= 0.58 * d {
                  let texture = abs(Int(current[k - 2]) - Int(current[k + 2]))
                    + abs(Int(current[k - 3840]) - Int(current[k + 3840]))
                  total += min(1, Double(diff - threshold) / contrast) * (0.25 + 0.75 * max(0, 1 - Double(texture) / 32))
                }
              }
              integral[y * w + x] = integral[(y - 1) * w + x] + total
            }
          }
        }
      }
      var best = 0.0, peak: Pixel?
      for y in ry..<(h - ry) {
        for x in rx..<(w - rx) {
          let a = (y - ry) * w + x
          let b = (y + ry) * w + x
          let sum = integral[b + rx] - integral[b - rx] - integral[a + rx] + integral[a - rx]
          let support = sum / Double(4 * rx * ry)
          guard support > minSupport, support > best else { continue }
          let p = Pixel(Double(x0 + 2 * x) + 0.75, Double(y0 + 2 * y) + 0.75)
          let start = previous?.1 ?? address
          let dx = (start.x - p.x) * burst.direction
          let dy = start.y - p.y
          let lag = burst.frames[previous?.0 ?? zero].time - burst.frames[i].time
          guard (0.002...0.011).contains(lag), dx > 0.22 * d, dx < 1650 * d * lag,
            abs(dy) <= 0.55 * dx + d else { continue }
          var cost = 0.0
          if let previous, found.count >= 2 {
            let end = found[found.count - 2]
            let factor = lag / (burst.frames[end.0].time - burst.frames[previous.0].time)
            let predicted = Pixel(start.x - factor * (end.1.x - start.x),
              start.y - factor * (end.1.y - start.y))
            let err = p.distance(predicted) / (d + 0.25 * dx)
            guard err <= 1.4 else { continue }
            cost = 0.65 * err * err
          } else if previous == nil {
            guard dx < 8.2 * d, abs(dy) < 2.4 * d else { continue }
            cost = 0.15 * dy * dy / (d * d)
          }
          let score = support / (1 + cost)
          if score > best { best = score; peak = p }
        }
      }
      if let peak { found.append((i, peak)) }
    }
    guard let a = found.first, let b = found.last, a.0 >= zero - 3,
      found.count >= 3, abs(a.1.x - b.1.x) >= 2 * d else { return [] }
    return found.reversed()
  }

  /// Extend the last observed edge through departure. Constant motion only
  /// centers the search. Never emit a prediction as an image observation.
  private static func extend(_ frames: inout [Frame], burst: StrikeCapture,
    masks: [Pixel?], address: Pixel, diameter d: Double) {
    let indices = frames.indices.filter { frames[$0].head != nil }
    guard indices.count >= 2, let last = indices.last, last < frames.count - 1,
      let base = burst.frames.first?.nativeLuma else { return }
    var i = indices[indices.count - 2], j = last
    for k in (last + 1)..<min(frames.count, burst.departure + 9) {
      let dt = frames[j].time - frames[i].time, gap = frames[k].time - frames[j].time
      guard (0.002...0.013).contains(dt), (0.002...0.009).contains(gap),
        let a = frames[i].head, let b = frames[j].head,
        let luma = burst.frames[k].nativeLuma else { break }
      let dx = (b.x - a.x) * gap / dt
      guard dx * burst.direction > 0, abs(dx) <= 14 * d else { break }
      let predicted = Pixel(b.x + dx * 0.9, b.y + (b.y - a.y) * gap / dt)
      let range = min(2.7 * d, 1.25 * d + abs(dx) * 0.3)
      let x0 = max(1, Int(2 * (predicted.x - range))), x1 = min(1919, Int(2 * (predicted.x + range)))
      let y0 = max(1, Int(2 * (predicted.y - 1.5 * d))), y1 = min(1079, Int(2 * (predicted.y + 1.5 * d)))
      guard x0 < x1, y0 < y1 else { break }
      var total = 0.0, center = SIMD2<Double>.zero
      var support = 0, minRow = y1, maxRow = y0
      base.withUnsafeBytes { (bg: UnsafeRawBufferPointer) in
        luma.withUnsafeBytes { (src: UnsafeRawBufferPointer) in
          for y in stride(from: y0, to: y1, by: 2) {
            for x in stride(from: x0, to: x1, by: 2) {
              let pixel = Pixel((Double(x) - 0.5) / 2, (Double(y) - 0.5) / 2)
              guard pixel.distance(address) > 0.59 * d,
                (masks[k].map { pixel.distance($0) > 0.69 * d } ?? true) else { continue }
              let n = y * 1920 + x
              let contrast = abs(Int(src[n]) - Int(bg[n]))
              if contrast < 22 { continue }
              let distance = pixel.distance(predicted) / d
              let w = min(1, Double(contrast) / 65) / (1 + distance * distance)
              center += w * SIMD2(pixel.x, pixel.y)
              total += w
              support += 1
              minRow = min(minRow, y)
              maxRow = max(maxRow, y)
            }
          }
        }
      }
      guard Double(support) >= d * d * 0.45, Double(maxRow - minRow) >= d * 1.6, total > 0 else {
        continue
      }
      let p = Pixel(center.x / total, center.y / total)
      guard (p.x - b.x) * burst.direction > 0, p.distance(predicted) <= range * 0.8 else { continue }
      frames[k].head = p
      i = j
      j = k
    }
  }
}

// Same regularized 1.36 m downswing arc and robust ray residual as
// rust/lead/src/solve.rs. The iPhone supplies its own measured target frame.
private enum LeadApproach {
  typealias Parameters = SIMD4<Double>
  struct Fit {
    let mph, attack, path: Double
    let samples: [(Int, Double)]
  }

  struct Observation {
    let index: Int
    let lag: Double
    let ray: V3
  }

  static func fit(frames: [LeadReplayFit.Frame], space: SwingSpace,
    impact: Double, readout: Double) -> Fit? {
    guard let forward = space.forward else { return nil }
    let axes = simd_double3x3(columns: (forward, simd_cross(space.up, forward), space.up))
    var samples = [Observation]()
    for (i, sample) in frames.enumerated() {
      guard let head = sample.head else { continue }
      let lag = impact - sample.time - readout * ((head.y + 0.5) / 540 - 0.5)
      guard (0.0008...0.027).contains(lag) else { continue }
      samples.append(Observation(index: i, lag: lag, ray: simd_normalize(space.ray(head))))
    }
    guard samples.count >= 3, let first = samples.first, let last = samples.last,
      last.lag <= 0.014, first.lag - last.lag >= 0.005 else { return nil }

    func position(_ p: Parameters, _ a: Double, _ lag: Double) -> V3 {
      let x = p.x * lag / 1.36, bend = 1 - cos(x)
      let v = V3(-0.020 - 1.36 * sin(x) + a * 1.36 * bend,
        p.w - p.y * lag - 0.56 * bend, -0.008 - p.z * lag + 1.14 * bend)
      return space.rest + axes * v
    }
    func solve(_ p: Parameters, _ a: Double, _ damping: Double?) -> (loss: Double, step: Parameters) {
      var h = simd_double4x4(diagonal: .zero), b = Parameters.zero
      var loss = (a / 0.55) * (a / 0.55)
      func add(_ j: Parameters, _ error: Double, _ w: Double) {
        for k in 0..<4 { h[k] += (w * j[k]) * j }
        b += (w * error) * j
      }
      for sample in samples {
        let lag = sample.lag, ray = sample.ray
        func reject(_ v: V3) -> V3 { v - simd_dot(v, ray) * ray }
        let residual = reject(position(p, a, lag))
        let sigma = 0.010 + 0.04 * p.x * lag * p.x * lag
        let d2 = simd_length_squared(residual)
        loss += log1p(d2 / (sigma * sigma))
        if damping == nil { continue }
        let x = p.x * lag / 1.36, s = sin(x)
        let change = V3(-cos(x) + a * s, -0.56 * s / 1.36, 1.14 * s / 1.36)
        let u = reject(axes * (lag * change))
        let v = reject(axes[1]), z = reject(axes[2])
        for i in 0..<3 {
          add(Parameters(u[i], -lag * v[i], -lag * z[i], v[i]), -residual[i], 1 / (sigma * sigma + d2))
        }
      }
      let speed = max(p.x, 9)
      let priors: [(Parameters, Double)] = [
        (Parameters(0, 1, 0, 0), speed * 0.12), (Parameters(0.04, 0, 1, 0), speed * 0.09),
        (Parameters(0, 0, 0, 1), 0.026),
      ]
      for (j, sd) in priors {
        let error = -simd_dot(j, p)
        loss += error * error / (sd * sd)
        if damping != nil { add(j, error, 1 / (sd * sd)) }
      }
      guard let damping else { return (loss, .zero) }
      for i in 0..<4 { h[i][i] = h[i][i] * (1 + damping) + 1e-8 }
      return (loss, h.inverse * b)
    }
    var lowest = Double.infinity, params = Parameters.zero, accel = 0.0
    for i in -4...5 {
      let a = 0.2 * Double(i)
      var p = Parameters.zero, best = Double.infinity
      for speed in 5...69 {
        let seed = Parameters(Double(speed), 0, -0.04 * Double(speed), 0)
        let cost = solve(seed, a, nil).loss
        if cost < best { best = cost; p = seed }
      }
      var damping = 0.001
      for _ in 0..<16 {
        let step = solve(p, a, damping).step
        guard simd_length_squared(step) >= 1e-9 else { break }
        let next = p + step
        let cost = solve(next, a, nil).loss
        if next.x > 4, next.x < 70, cost < best {
          best = cost
          p = next
          damping = max(1e-7, damping / 3)
        } else { damping *= 10 }
      }
      if best < lowest { lowest = best; params = p; accel = a }
    }
    let p = params
    let path = atan2(p.y, p.x) * 180 / .pi
    let attack = atan2(p.z, hypot(p.x, p.y)) * 180 / .pi
    guard p.x > 5, p.x < 69, abs(attack) < 30, abs(path) < 35 else { return nil }
    var supported = [(Int, Double)]()
    for sample in samples {
      let pos = position(p, accel, sample.lag)
      guard pos.z > 0.04267, simd_length(simd_cross(pos, sample.ray)) < 0.075 else { continue }
      let x = p.x * sample.lag / 1.36, s = sin(x)
      let v = V3(p.x * (cos(x) - accel * s), p.y + 0.56 * p.x * s / 1.36,
        p.z - 1.14 * p.x * s / 1.36)
      let mph = simd_length(v) / 0.44704
      if (0.1...180).contains(mph) { supported.append((sample.index, mph)) }
    }
    guard supported.count >= 3, supported.count * 3 >= samples.count * 2 else { return nil }
    return Fit(mph: simd_length(V3(p.x, p.y, p.z)) / 0.44704,
      attack: attack, path: path, samples: supported)
  }
}

// Native luma ridge detector. As in the reviewed Rust replay, it requires
// contrast across the shaft and motion at that same pixel on either side.
private enum LeadShaft {
  struct Candidate {
    let slope, offset, score: Double
    let top, bottom: Pixel
  }
  static func follow(_ frames: inout [LeadReplayFit.Frame], burst: StrikeCapture,
    masks: [Pixel?], diameter d: Double, target: SIMD2<Double>) {
    var options = [[Candidate]](repeating: [], count: frames.count)
    for i in 1..<(frames.count - 1) {
      guard let head = frames[i].head, frames[i].time - frames[i - 1].time <= 0.0054,
        frames[i + 1].time - frames[i].time <= 0.0054,
        let before = burst.frames[i - 1].nativeLuma, let image = burst.frames[i].nativeLuma,
        let after = burst.frames[i + 1].nativeLuma else { continue }
      options[i] = candidates(before: before, image: image, after: after,
        head: head, ball: masks[i], diameter: d * 2)
    }
    // A bright shadow can dominate more than one exposure. Prefer a
    // continuous, supported sequence to an isolated high-scoring ridge.
    // Every endpoint still belongs to its own exposure. Never bridge gaps.
    let limit = 11.0 * Double.pi / 180
    struct Link {
      let peak: Candidate
      var score: Double
      var parent: Int?
    }
    var chain = [[Link]](repeating: [], count: frames.count)
    var accepted = [Candidate?](repeating: nil, count: frames.count)
    for i in 1..<(frames.count - 1) {
      var slopes = Set<Double>()
      for c in options[i] where slopes.insert(c.slope).inserted {
        var link = Link(peak: c, score: min(c.score, 12))
        for (j, prior) in chain[i - 1].enumerated() {
          let angle = abs(atan(c.slope) - atan(prior.peak.slope))
          let shift = abs(c.offset - prior.peak.offset)
          guard angle <= limit, shift < 1.45 else { continue }
          let cost = 4 * angle / limit + 3 * shift
          let score = min(c.score, 12) + prior.score + 7 - cost
          if score > link.score { link.score = score; link.parent = j }
        }
        chain[i].append(link)
      }
    }
    var end = frames.count - 2
    while end >= 1 {
      var best = 0.0, at = end, link: Int?
      var start = end
      while start >= 1 && !chain[start].isEmpty {
        for (n, option) in chain[start].enumerated() where option.score > best {
          best = option.score
          link = n
          at = start
        }
        start -= 1
      }
      while let n = link {
        let selected = chain[at][n]
        if selected.parent != nil || accepted[at + 1] != nil || selected.peak.score >= 6 {
          accepted[at] = selected.peak
        }
        link = selected.parent
        at -= 1
      }
      end = start - 1
    }
    for i in 1..<(frames.count - 1) {
      guard let line = accepted[i] else { continue }
      let v = SIMD2(line.top.x - line.bottom.x, line.top.y - line.bottom.y)
      let cross = target.y * v.x - target.x * v.y
      frames[i].shaftDegrees = atan2(cross, simd_dot(target, v)) * 180 / .pi
      frames[i].shaftTop = line.top
      frames[i].shaftBottom = line.bottom
    }
  }

  private static func candidates(before: Data, image: Data, after: Data,
    head: Pixel, ball: Pixel?, diameter d: Double) -> [Candidate] {
    let width = 1920, rows = 42
    let cx = head.x * 2 + 0.5, cy = head.y * 2 + 0.5
    let heights = (0..<rows).map { 0.95 + 0.18 * Double($0) }
    let wide = Int((0.54 * d).rounded()), narrow = Int((0.26 * d).rounded())
    let radius = Int((0.14 * d).rounded())
    var scores = [Double](repeating: 0, count: rows * width)
    func ridge(_ mid: Double, _ left: Double, _ right: Double) -> Double {
      max(0, mid - max(left, right), min(left, right) - mid)
    }
    func mean(_ bytes: UnsafeRawBufferPointer, _ p: Int) -> Double {
      var sum = 0
      for j in [p - width, p, p + width] {
        sum += Int(bytes[j - 1]) + Int(bytes[j]) + Int(bytes[j + 1])
      }
      return Double(sum) / 9
    }
    func collect(_ a: UnsafeRawBufferPointer, _ b: UnsafeRawBufferPointer, _ c: UnsafeRawBufferPointer) {
      for (j, h) in heights.enumerated() {
        let y = Int((cy - h * d).rounded())
        guard (1..<1079).contains(y) else { continue }
        let half = (2 + h * 0.7) * d
        let lo = max(Int(cx - half), wide + 1)
        let hi = min(Int(cx + half), width - wide - 1)
        guard hi > lo else { continue }
        var prefix = [Double](repeating: 0, count: width + 1)
        for x in lo..<hi {
          prefix[x + 1] = prefix[x]
          if let ball, hypot(2 * ball.x + 0.5 - Double(x), 2 * ball.y + 0.5 - Double(y)) < 0.8 * d {
            continue
          }
          let k = y * width + x
          let mid = mean(b, k)
          let motion = ridge(mid, mean(a, k), mean(c, k))
          guard motion >= 7 else { continue }
          let strong = ridge(mid, mean(b, k - narrow), mean(b, k + narrow))
          let broad = ridge(mid, mean(b, k - wide), mean(b, k + wide))
          let edge = max(strong, 0.8 * broad)
          prefix[x + 1] += min(1, motion / 38) * min(1, edge / 34)
        }
        for x in lo..<hi {
          let sum = prefix[min(hi, x + radius + 1)] - prefix[max(lo, x - radius)]
          scores[j * width + x] = sum / Double(2 * radius + 1)
        }
      }
    }
    before.withUnsafeBytes { (a: UnsafeRawBufferPointer) in
      image.withUnsafeBytes { (b: UnsafeRawBufferPointer) in
        after.withUnsafeBytes { (c: UnsafeRawBufferPointer) in collect(a, b, c) }
      }
    }
    var result = [Candidate]()
    var support = [Int](repeating: 0, count: rows)
    for k in -40...40 {
      let slope = Double(k) * 0.015
      for n in -20...31 {
        // The phone approach tracker seeds the leading edge, so leave
        // room on both sides of that edge for the shaft.
        let offset = Double(n) * 0.05
        let intercept = cx + d * (offset - 0.65 * slope)
        var total = 0.0, count = 0
        for j in heights.indices {
          let x = Int((intercept + slope * d * heights[j]).rounded())
          if !(0..<width).contains(x) { continue }
          let value = scores[j * width + x]
          total += value
          if value >= 0.12 { support[count] = j; count += 1 }
        }
        guard count >= 9, total >= 2.8 else { continue }
        let first = support[1], last = support[count - 2]
        guard last - first >= 15, heights[first] <= 4.5 else { continue }
        func point(_ row: Int) -> Pixel {
          let height = d * heights[row]
          return Pixel((intercept + slope * height - 0.5) / 2, (cy - height - 0.5) / 2)
        }
        result.append(Candidate(slope: slope, offset: offset, score: total,
          top: point(last), bottom: point(first)))
      }
    }
    return result.sorted { $0.score > $1.score }
  }
}

/// Review-only face template in the measured target basis. Neither a fitted
/// normal nor a point on the extended plane establishes physical face contact.
struct LeadFaceFit: Codable {
  let yawDegrees, toeMM, highMM: Double
  private typealias P = SIMD2<Double>
  private struct View {
    let body: P
    let ball: P?
    let luma: Data
    let time: Double
  }

  private struct Template {
    let yaw: Double
    let contact, toe, high, offset, half: P

    init?(_ space: SwingSpace, yaw: Double, loft: Double, broad: Bool) {
      guard let forward = space.forward else { return nil }
      let right = simd_cross(space.up, forward)
      let a = yaw * .pi / 180, l = loft * .pi / 180
      let flat = cos(a) * forward + sin(a) * right
      let normal = cos(l) * flat + sin(l) * space.up
      let across = cos(a) * right - sin(a) * forward
      let vertical = cos(l) * space.up - sin(l) * flat
      let tangent = space.rest - normal * space.radius
      func project(_ v: V3) -> P? { space.project(v).map { P($0.x, $0.y) } }
      func axis(_ d: V3) -> P? {
        guard let a = project(tangent + d * 0.02), let b = project(tangent - d * 0.02)
        else { return nil }
        return (a - b) / 40
      }
      guard let at = project(tangent), let body = project(tangent - normal * (broad ? 0.044 : 0.006)),
        let acrossPixels = axis(across), let upPixels = axis(vertical) else { return nil }
      self.yaw = yaw
      contact = at
      toe = acrossPixels
      high = upPixels
      half = broad ? P(48, 23) : P(42, 24)
      offset = at - body
    }

    // Twenty samples around the projected rim and their outward normals.
    var probes: [(P, P)] {
      let width = half.x * toe, height = half.y * high
      return (0..<20).compactMap { j in
        let angle = Double(j) * .pi / 10
        let radial = cos(angle) * width + sin(angle) * height
        let tangent = cos(angle) * height - sin(angle) * width
        let n = P(tangent.y, -tangent.x)
        guard simd_length(n) > 0.01 else { return nil }
        return (radial, simd_normalize(n) * (simd_dot(n, radial) < 0 ? -1.0 : 1.0))
      }
    }
  }

  // Regularized inversion in image space, as in the Rust contact diagnostic.
  // Coordinates stay signed and unbounded. Do not snap a miss to the rim.
  static func displacement(toe: SIMD2<Double>, high: SIMD2<Double>,
    residual: SIMD2<Double>, sigma: SIMD2<Double>) -> SIMD2<Double> {
    let t = toe / sigma, h = high / sigma, r = residual / sigma
    let a = simd_dot(t, t) + 1.0 / 400, b = simd_dot(t, h), c = simd_dot(h, h) + 1.0 / 144
    let x = simd_dot(t, r), y = simd_dot(h, r)
    return P(c * x - b * y, a * y - b * x) / (a * c - b * b)
  }

  private static func index(_ p: P) -> Int? {
    let native = 2.0 * p + P(repeating: 0.5)
    guard (0..<1919.5).contains(native.x), (0..<1079.5).contains(native.y) else { return nil }
    return Int(native.y.rounded()) * 1920 + Int(native.x.rounded())
  }

  // The image interior must move relative to the background. Exclude the
  // ball and require a distinct rim in at least two different exposures.
  private static func response(_ probes: [(P, P)], _ shift: P, _ views: [View],
    _ background: Data, _ diameter: Double) -> Double? {
    var count = 0, supported = 0
    var total = 0.0
    for view in views {
      var hits = 0
      let center = view.body + shift
      for (radial, normal) in probes {
        let p = center + radial
        if let ball = view.ball, simd_distance(p, ball) < 0.68 * diameter { continue }
        let delta = normal * (0.1 * diameter)
        guard let i = index(p - delta), let j = index(p + delta) else { continue }
        let inner = Double(view.luma[i]), outer = Double(view.luma[j])
        let motion = min(1, abs(inner - Double(background[i])) / 42)
        let still = 1 - min(1, abs(outer - Double(background[j])) / 42)
        let value = motion * (0.65 * min(1, abs(inner - outer) / 38) + 0.35 * still)
        if value >= 0.2 { hits += 1 }
        count += 1
        total += value
      }
      if hits >= 3 { supported += 1 }
    }
    guard supported >= 2, count >= 20 else { return nil }
    return total / Double(count)
  }

  static func measure(burst: StrikeCapture, head: [StrikeSample], impactSeconds: Double?) -> Self? {
    guard burst.hasNativeLead, let live = burst.live3D, live.model == LiveBall3D.mainVersion,
      let space = live.space, let address = live.addressCheck, let impact = impactSeconds,
      let first = burst.frames.first, let base = first.nativeLuma, base.startIndex == 0,
      first.time < impact - 0.012, (6...80).contains(address.fittedDiameter) else { return nil }
    let diameter = address.fittedDiameter
    let origin = P(address.fitted.x, address.fitted.y)
    let ball = live.replaySamples(live.observations, times: burst.frames.map(\.time))
    let views: [View] = head.compactMap { h in
      let dt = h.time - impact
      guard (-0.009...0.006).contains(dt),
        let plane = burst.frames.first(where: { $0.time == h.time })?.nativeLuma,
        plane.startIndex == 0 else { return nil }
      let mask = dt < 0 ? origin : ball.first(where: { $0.time == h.time }).map { P($0.x, $0.y) }
      return View(body: P(h.x, h.y), ball: mask, luma: plane, time: h.time)
    }
    guard let a = views.last(where: { $0.time <= impact }),
      let b = views.first(where: { $0.time > impact }),
      (0.002...0.0086).contains(b.time - a.time) else { return nil }
    let velocity = (b.body - a.body) / (b.time - a.time)
    let center = a.body + velocity * (impact - a.time)
    guard simd_distance(center, origin) <= diameter * 2.5 else { return nil }
    let name = (burst.club ?? "").lowercased()
    let broad = ["driver", "wood", "hybrid"].contains(where: { name.contains($0) })
    let lofts: [Double] = broad ? [7, 12, 17, 22] : [15, 25, 35, 45]
    var best: (score: Double, model: Template, shift: P)?
    for yaw in [-16.0, -8, 0, 8, 16] {
      for loft in lofts {
        guard let model = Template(space, yaw: yaw, loft: loft, broad: broad) else { continue }
        let probes = model.probes
        for x in -2...2 {
          for y in -2...2 {
            let offset = P(Double(x), Double(y)) * (diameter * 0.09)
            let shift = model.offset + offset
            guard let edge = response(probes, shift, views, base, diameter) else { continue }
            let score = edge - 0.62 * simd_length_squared(offset) / (diameter * diameter)
              - 0.028 * pow(yaw / 16, 2) - 0.018 * pow((loft - lofts[1]) / 12, 2)
            if score > (best?.score ?? -.infinity) { best = (score, model, shift) }
          }
        }
      }
    }
    guard let best else { return nil }
    let sigma = P(hypot(diameter * 0.21, simd_length(velocity) * 0.00045), diameter * 0.17)
    let point = displacement(toe: best.model.toe, high: best.model.high,
      residual: best.model.contact - center - best.shift, sigma: sigma)
    guard point.x.isFinite, point.y.isFinite else { return nil }
    return Self(yawDegrees: best.model.yaw, toeMM: point.x, highMM: point.y)
  }
}
