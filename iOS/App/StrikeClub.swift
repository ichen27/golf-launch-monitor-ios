import Foundation

/// Estimates from the visible leading edge in the final approach. The reference
/// plane passes through the resting ball center. A single view cannot recover
/// attack angle, loft, vertical strike height or the true face normal.
struct StrikeClub {
  let speedMPS, pathDeg: Double
  let faceDeg, lateralMM: Double?
  let points: [StrikeSample]
  // The trail-side model estimates contact height and dynamic loft from motion.
  var heightMM: Double? = nil
  var loftDeg: Double? = nil
  // Conditional silhouette diagnostics only. Neither score identifies the
  // exact club, nor establishes the accuracy of the delivery estimates.
  var woodProbability: Double? = nil
  var imageConfidence: Double? = nil
  struct EdgeFit {
    let alongRMS, crossRMS, angleRMS: Double
    let normals: Int
  }
  var edgeFit: EdgeFit?

  private struct Edge {
    let point: StrikeSample
    let x, y: Double  // metres on the ball-center plane
    let tangent: SIMD2<Double>?  // metres per image row, before rolling-shutter correction
  }

  struct Plane {
    let center: SIMD2<Double>
    let origin: SIMD2<Double>
    let depth, focal, s, c, direction: Double
    let rollSin, rollCos: Double

    static func level(_ p: SIMD2<Double>, _ sine: Double, _ cosine: Double) -> SIMD2<Double> {
      SIMD2(p.x * cosine + p.y * sine, p.y * cosine - p.x * sine)
    }

    init(_ shot: StrikeCapture, _ rest: StrikeSample) {
      self.init(width: shot.width, height: shot.height, fov: shot.fov, tilt: shot.tilt,
        roll: shot.roll, direction: shot.direction, rest: rest,
        ballMeters: shot.foam.map { $0.diameterMM / 1000 } ?? 0.04267)
    }

    init(
      width: Int, height: Int, fov: Double, tilt: Double, roll: Double, direction: Double,
      rest: StrikeSample, ballMeters: Double
    ) {
      center = SIMD2(Double(width - 1), Double(height - 1)) / 2
      focal = 0.5 * Double(width) / tan(fov * .pi / 360)
      rollSin = sin(roll * .pi / 180)
      rollCos = cos(roll * .pi / 180)
      origin = Self.level((SIMD2(rest.x, rest.y) - center) / focal, rollSin, rollCos)
      // Perspective enlarges a sphere's area-equivalent diameter off axis.
      let correction = sqrt(sqrt(1 + (origin * origin).sum()))
      depth = focal * ballMeters * correction / rest.diameter
      s = sin(tilt * .pi / 180)
      c = cos(tilt * .pi / 180)
      self.direction = direction
    }

    func project(_ x: Double, _ y: Double) -> SIMD2<Double> {
      // Use the same gravity-aligned axes as the launch fit while retaining
      // sensor row coordinates for rolling-shutter timing.
      let ray = Self.level((SIMD2(x, y) - center) / focal, rollSin, rollCos)
      let z = depth * (s + c * origin.y) / (s + c * ray.y)
      let p = (ray * z - origin * depth) * direction
      return SIMD2(p.x, p.y / s)
    }
  }

  static func detect(_ burst: StrikeCapture, launch: StrikeLaunch?) -> StrikeClub? {
    observed(burst, launch: launch).delivery
  }

  static func observed(_ burst: StrikeCapture, launch: StrikeLaunch?)
    -> (delivery: StrikeClub?, points: [StrikeSample])
  {
    guard let approach = approach(burst, launch: launch) else { return (nil, []) }
    let delivery = fit(
      approach.track, impact: approach.impact, timed: launch != nil,
      rowTime: burst.assumedReadoutSeconds / 540)
    return (delivery, approach.track.map(\.point))
  }

  /// Keep only observed edge positions for replay. An unscored rehearsal or
  /// a failed delivery fit can still have a clearly moving head in the image.
  static func replayPoints(_ burst: StrikeCapture, launch: StrikeLaunch?) -> [StrikeSample] {
    approach(burst, launch: launch)?.track.map(\.point) ?? []
  }

  private static func approach(_ burst: StrikeCapture, launch: StrikeLaunch?)
    -> (track: [Edge], impact: Double)?
  {
    guard burst.width == 960, burst.height == 540, abs(burst.direction) == 1,
      (45...75).contains(burst.tilt), abs(burst.roll) <= 1.5, (30...100).contains(burst.fov),
      let rest = burst.samples.first, (10...84).contains(rest.diameter),
      (0..<960).contains(rest.x), (0..<540).contains(rest.y),
      let first = burst.frames.first, burst.departure >= 4,
      burst.frames.allSatisfy({ $0.pixels.count == burst.width * burst.height }),
      zip(burst.frames, burst.frames.dropFirst()).allSatisfy({ $0.time < $1.time })
    else { return nil }
    let departure = burst.frames[burst.departure].time
    let impact = launch?.impactSeconds ?? (rest.time + departure) / 2
    guard impact.isFinite, impact >= rest.time, impact - rest.time <= 0.018 else { return nil }
    let plane = Plane(burst, rest)
    let native = burst.hasNativeLead
    let background = native ? first.nativeLuma : first.pixels
    guard let background else { return nil }
    let edges: [Edge] = background.withUnsafeBytes { (base: UnsafeRawBufferPointer) in
      burst.frames.dropFirst().compactMap { frame in
        guard frame.time <= impact, impact - frame.time <= 0.034 else { return nil }
        guard let pixels = native ? frame.nativeLuma : frame.pixels else { return nil }
        return pixels.withUnsafeBytes { (current: UnsafeRawBufferPointer) in
          locate(base, current, time: frame.time, rest: rest, plane: plane, scale: native ? 2 : 1)
        }
      }
    }
    guard let track = visibleEdges(edges, impact: impact) else { return nil }
    return (track, impact)
  }

  private struct Row {
    let y, front, width: Int
  }

  /// A live preview of an observed leading edge, not a fitted path or delivery.
  /// The reference and current image must use the same luma or foam projection.
  static func preview(
    reference: [UInt8], current: UnsafeBufferPointer<UInt8>, rest: StrikeSample, plane: Plane
  ) -> StrikeSample? {
    guard reference.count == 960 * 540, current.count == reference.count,
      (0..<960).contains(rest.x), (0..<540).contains(rest.y), (9...84).contains(rest.diameter)
    else { return nil }
    return reference.withUnsafeBytes { base in
      locate(base, UnsafeRawBufferPointer(current), time: rest.time, rest: rest, plane: plane)?.point
    }
  }

  /// Pull one strong moving chord per row. Reject the thin shaft, long
  /// shadows and any head whose approach structure runs off the image.
  private static func locate(
    _ base: UnsafeRawBufferPointer, _ image: UnsafeRawBufferPointer, time: Double,
    rest: StrikeSample, plane: Plane, scale: Int = 1
  ) -> Edge? {
    let factor = Double(scale)
    let width = 960 * scale, height = 540 * scale
    guard base.count == width * height, image.count == base.count else { return nil }
    let d = rest.diameter * factor
    let u0 = (rest.x + 0.5) * factor - 0.5
    let v0 = (rest.y + 0.5) * factor - 0.5
    let a = max(0, Int(v0 - 7 * d))
    let b = min(height - 1, Int(v0 + 4 * d))
    let left = plane.direction > 0 ? 0 : max(0, Int(u0 - d / 2))
    let right = plane.direction > 0 ? min(width - 1, Int(u0 + d / 2)) : width - 1
    let narrow = max(3, Int(0.30 * d))
    var bands: [[Row]] = []
    for row in a...b {
      let offset = row * width
      var best: Row?
      var strength = 0
      var u = left
      while u <= right {
        func delta(_ x: Int) -> Int { abs(Int(image[offset + x]) - Int(base[offset + x])) }
        guard delta(u) >= 22 else {
          u += 1
          continue
        }
        let start = u
        var last = u
        var total = 0
        repeat {
          let difference = delta(u)
          if difference >= 22 {
            last = u
            total += difference
          }
          u += 1
        } while u <= right && u - last <= 2 * scale
        let size = last - start + 1
        guard size >= narrow, Double(size) < d * 3.7, start > left, last < right, total > strength
        else { continue }
        best = Row(y: row, front: plane.direction > 0 ? last : start, width: size)
        strength = total
      }
      guard let best else { continue }
      if let prev = bands.last?.last, best.y - prev.y <= 2 * scale,
        abs(best.front - prev.front) < Int(0.65 * d)
      {
        bands[bands.count - 1].append(best)
      } else {
        bands.append([best])
      }
    }
    var candidate: Edge?
    var score = 0
    for band in bands {
      guard Double(band.count) >= d * 0.85 else { continue }
      // A hosel or shaft can join the heel. The wider chords locate the body.
      let cutoff = Double(band.map(\.width).max() ?? 0) * 0.48
      let body = band.filter { Double($0.width) >= cutoff }
      guard let top = body.first, let bottom = body.last else { continue }
      let span = Double(bottom.y - top.y + 1)
      let mid = Double(top.y + bottom.y) / 2
      guard (0.9...3.6).contains(span / d), Double(body.count) > 0.72 * span else { continue }
      let core = body.filter { abs(Double($0.y) - mid) <= 0.36 * span }
      guard core.count >= 7 else { continue }
      let signal = core.reduce(0) { $0 + $1.width }
      guard signal > score else { continue }
      let fit = Line(core.map { (Double($0.y), Double($0.front)) })
      // Fit the edge before converting it to the common camera coordinates.
      func grid(_ value: Double) -> Double { (value + 0.5) / factor - 0.5 }
      let x = grid(fit.at(mid) + 0.5 * plane.direction)
      let p = plane.project(x, grid(mid))
      guard p.x < 0, p.x > -1.2, abs(p.y) < 0.085 + 0.55 * abs(p.x),
        abs(fit.slope) < 1, fit.rms <= 0.18 * d
      else { continue }
      let from = plane.project(grid(fit.at(mid - factor)), grid(mid) - 1)
      let to = plane.project(grid(fit.at(mid + factor)), grid(mid) + 1)
      let supported = fit.rms < 0.055 * d && Double(core.count) > 0.70 * d
      let point = StrikeSample(x: x, y: grid(mid), diameter: span / factor, time: time)
      candidate = Edge(point: point, x: p.x, y: p.y, tangent: supported ? (to - from) / 2 : nil)
      score = signal
    }
    return candidate
  }

  private struct Line {
    let x, y, slope, rms: Double
    init(_ pairs: [(Double, Double)]) {
      let n = Double(pairs.count)
      let mx = pairs.reduce(0) { $0 + $1.0 } / n
      let my = pairs.reduce(0) { $0 + $1.1 } / n
      let xx = pairs.reduce(0) { $0 + pow($1.0 - mx, 2) }
      let xy = pairs.reduce(0) { $0 + ($1.0 - mx) * ($1.1 - my) }
      let m = xy / max(xx, 1e-12)
      x = mx
      y = my
      slope = m
      rms = sqrt(pairs.reduce(0) { $0 + pow($1.1 - my - m * ($1.0 - mx), 2) } / n)
    }
    func at(_ value: Double) -> Double { y + slope * (value - x) }
  }

  /// Orthogonalize the quadratic term against the fitted line so samples
  /// need not be equally spaced. Coefficients use seconds relative to impact.
  private struct Arc {
    let line, chord, bend: Line
    init(_ pairs: [(Double, Double)]) {
      let trend = Line(pairs)
      let basis = Line(pairs.map { ($0.0, $0.0 * $0.0) })
      line = trend
      chord = basis
      bend = Line(pairs.map { t, p in (t * t - basis.at(t), p - trend.at(t)) })
    }
    func at(_ t: Double) -> Double { line.at(t) + bend.slope * (t * t - chord.at(t)) }
    func speed(_ t: Double) -> Double { line.slope + bend.slope * (2 * t - chord.slope) }
  }

  private static func visibleEdges(_ edges: [Edge], impact: Double) -> [Edge]? {
    // Follow a single contiguous approach ending close to the ball. Require
    // independent centers spanning several ball widths before extrapolating.
    var track = [Edge]()
    for edge in edges.reversed() {
      if let next = track.last {
        let dt = next.point.time - edge.point.time
        guard dt <= 0.013, (4...80).contains((next.x - edge.x) / dt),
          abs(next.y - edge.y) < 0.8 * (next.x - edge.x) + 0.012,
          (0.65...1.55).contains(edge.point.diameter / next.point.diameter)
        else { continue }
      } else if impact - edge.point.time > 0.010 || edge.x < -0.33 {
        continue
      }
      track.append(edge)
      if track.count == 5 { break }
    }
    guard track.count >= 3, let last = track.first, let first = track.last,
      last.x - first.x >= 0.12
    else { return nil }
    return Array(track.reversed())
  }

  private static func fit(_ track: [Edge], impact: Double, timed: Bool, rowTime: Double)
    -> StrikeClub?
  {
    guard let last = track.last else { return nil }
    func time(_ edge: Edge) -> Double {
      edge.point.time + rowTime * (edge.point.y - 269.5) - impact
    }
    // Perspective magnifies the elevated club early in its approach. Fit both
    // projected coordinates against time and take the tangent at the ball.
    let along = Arc(track.map { (time($0), $0.x) })
    let cross = Arc(track.map { (time($0), $0.y) })
    let target = -0.04267 / 2
    guard along.bend.rms < 0.006, cross.bend.rms < 0.006, along.speed(0) > 4 else { return nil }
    let contact = (target - along.at(0)) / along.speed(0)
    let dx = along.speed(contact)
    let dy = cross.speed(contact)
    guard abs(contact) < (timed ? 0.0025 : 0.005),
      (0.65...1.35).contains(dx / along.line.slope),
      abs(cross.bend.slope) < 1.5 * dx * dx
    else { return nil }
    let path = atan2(dy, dx)
    let speed = hypot(dx, dy)
    let y = cross.at(contact)
    guard abs(path) < .pi / 6, (5...70).contains(speed), abs(y) < 0.072 else { return nil }
    var face: Double?
    var lateral: Double?
    // The leading edge moves between exposures of adjacent sensor rows. Undo
    // its apparent shear using the local velocity and assumed sweep duration.
    let normals: [(Double, Double)] = track.compactMap { edge in
      guard let observed = edge.tangent else { return nil }
      let t = time(edge)
      let corrected = observed - SIMD2(along.speed(t), cross.speed(t)) * rowTime
      return (edge.x, atan(-corrected.x / corrected.y))
    }
    var angleRMS = 0.0
    if normals.count >= 3, let end = normals.last, end.0 >= -0.18 {
      let rotation = Line(normals)
      let angle = rotation.at(target)
      if rotation.rms < 0.045, abs(rotation.slope) < 1.5, abs(angle) < .pi / 6 {
        angleRMS = rotation.rms
        face = angle * 180 / .pi
        // Tangential distance from the visible edge midpoint to the ball.
        // This signed proxy is not a measurement of vertical strike location.
        let offset = 1000 * (target * sin(angle) - y * cos(angle))
        if abs(offset) < 55, cross.bend.rms < 0.004, last.x >= -0.18 { lateral = offset }
      }
    }
    return StrikeClub(
      speedMPS: speed, pathDeg: path * 180 / .pi,
      faceDeg: face, lateralMM: lateral, points: track.map(\.point),
      edgeFit: EdgeFit(alongRMS: along.bend.rms, crossRMS: cross.bend.rms,
        angleRMS: angleRMS, normals: normals.count))
  }
}
