import Foundation
import simd

/// Short, free-flight reconstruction for live capture and review. A single camera sees bearings,
/// not depth. The fixed resting position supplies scale. No target or launch
/// prediction acts as a prior on the outgoing direction.
struct AirborneTrack: Codable {
  /// Inlier center measurements and fitted positions at the same timestamps.
  /// These are camera coordinates. Pre-impact rest samples are not emitted.
  let points: [SwingPoint]
  let velocity: V3
  let impactTime: Double
  let residualPixels: Double
  /// Local sensitivity to observation noise, conditional on the saved mount
  /// and rest position. These exclude errors in scale, timing and camera pose.
  let velocitySigma: V3
  let impactSigmaSeconds: Double
  let diameterCount: Int
  let launchSigma: LaunchSigma?

  struct LaunchSigma: Codable {
    let speedMPS, elevationDegrees, directionDegrees: Double
  }

  // Optional for decoding older review sidecars. A good center fit cannot
  // establish physical scale when the observed sizes strongly contradict it.
  private(set) var scaleConflict: Bool?

  enum Issue: String, Codable {
    case invalidCalibration, tooFewCenters, timing, stationary, noConsensus, belowSurface
    case insufficientSpan, scaleConflict, depth, speed, elevation, direction

    var message: String {
      switch self {
      case .invalidCalibration: return "Recheck the camera height and the ball on the mat."
      case .tooFewCenters: return "Too few ball detections. Use more light and keep the flight in view."
      case .timing: return "Check the impact frame. Ball timing was uncertain."
      case .stationary: return "No clear ball movement after impact."
      case .noConsensus: return "The detections did not follow one flight. Keep the launch area clear."
      case .belowSurface: return "The flight crossed the mat. Recheck ball position and tee height."
      case .insufficientSpan: return "Keep more of the ball’s flight in view."
      case .scaleConflict: return "Ball size disagrees with setup. Check the ball type and camera height."
      case .depth: return "Depth was uncertain. Keep more of the early flight in view."
      case .speed: return "Speed was uncertain. Keep more of the early flight in view."
      case .elevation: return "Launch angle was uncertain. Keep the ball visible after impact."
      case .direction: return "Direction was uncertain. Keep the ball visible after impact."
      }
    }
  }

  struct Assessment {
    let track: AirborneTrack?
    let issue: Issue?

    init(_ issue: Issue) {
      self.track = nil
      self.issue = issue
    }

    init(track: AirborneTrack) {
      self.track = track
      self.issue = track.uncertainty
    }
  }

  /// Twice the local noise sensitivity must fit inside every launch tolerance.
  /// This is conditional on the measured pose, scale and timing.
  var uncertainty: Issue? {
    if scaleConflict == true { return .scaleConflict }
    guard let s = launchSigma else { return .depth }
    if 2 * s.speedMPS > 3 * 0.44704 { return .speed }
    if 2 * s.elevationDegrees > 1.5 { return .elevation }
    if 2 * s.directionDegrees > 1.5 { return .direction }
    return nil
  }

  var lowConfidence: Bool { uncertainty != nil }

  /// Seconds relative to estimated contact or the first moving detection.
  /// Allow a few missing frames around contact, but never extrapolate a
  /// remote launch from a later segment, bounce or return.
  static func fit(_ samples: [SwingObservation], in space: SwingSpace) -> Self? {
    assess(samples, in: space).track
  }

  static func assess(_ samples: [SwingObservation], in space: SwingSpace) -> Assessment {
    guard (50...6000).contains(space.fx), (50...6000).contains(space.fy),
      space.cx.isFinite, space.cy.isFinite, abs(simd_length(space.up) - 1) < 0.01,
      (0.005...0.05).contains(space.radius), simd_length(space.rest) < 15,
      space.rest.z > 2 * space.radius, let address = space.project(space.rest),
      space.height.isFinite, space.height > space.radius,
      abs(space.height + simd_dot(space.origin, space.up)) < 0.001,
      (space.radius - 0.001...space.radius + 0.103).contains(simd_dot(space.rest - space.origin, space.up))
    else { return Assessment(.invalidCalibration) }
    let data = samples.filter {
      $0.usable && (-0.03...0.1).contains($0.time) && $0.confidence >= 0.1
    }.sorted { $0.time < $1.time }
    guard data.count >= 4 else { return Assessment(.tooFewCenters) }
    guard data.count <= 128, zip(data, data.dropFirst()).allSatisfy({ $0.time < $1.time })
    else { return Assessment(.timing) }
    guard data.contains(where: { $0.pixel.distance(address) >= 5 })
    else { return Assessment(.stationary) }
    let solver = Solver(space: space, data: data)
    guard let seed = solver.seed() else { return Assessment(.noConsensus) }
    return solver.result(solver.refine(seed))
  }

  private typealias Parameters = SIMD4<Double>  // velocity (m/s), impact (ms)
  private typealias XY = SIMD2<Double>

  private struct Equations {
    var cost = 0.0
    var normal = simd_double4x4(diagonal: .zero)
    var rhs = Parameters.zero

    mutating func add(_ jacobian: Parameters, _ error: Double, _ weight: Double) {
      let weighted = weight * jacobian
      for axis in 0..<4 { normal[axis] += weighted * jacobian[axis] }
      rhs += weighted * error
    }
  }

  private struct Solver {
    let space: SwingSpace
    let data: [SwingObservation]

    var gravity: V3 { -9.80665 * space.up }
    var sizeScale: Double { 2 * space.radius * sqrt(space.fx * space.fy) }

    func diameter(_ sample: SwingObservation) -> Double? {
      guard let d = sample.diameter, (1.5...140).contains(d) else { return nil }
      return d
    }

    /// At a fixed impact time each ray implies v.xy = b + ray.xy * v.z.
    /// Intersect pairs of these lines to seed the fit. Sampling across time
    /// keeps this bounded and lets an isolated false center lose consensus.
    func seed() -> Parameters? {
      var best: Parameters?
      var cost = Double.infinity
      let moving = data.filter { $0.time > -0.020 }
      let count = min(10, moving.count)
      guard count >= 4 else { return nil }
      let chosen = (0..<count).map { moving[$0 * (moving.count - 1) / (count - 1)] }
      for ms in -20...10 {
        var lines: [(ray: XY, b: XY)] = []
        for sample in chosen {
          let dt = sample.time - Double(ms) * 0.001
          guard dt > 0.00025 else { continue }
          let base = space.rest + (0.5 * dt * dt) * gravity
          let ray = space.ray(sample.pixel)
          let r = XY(ray.x, ray.y)
          let b = (r * base.z - XY(base.x, base.y)) / dt
          func trial(_ depth: Double) {
            let v = b + depth * r
            let p = Parameters(v.x, v.y, depth, Double(ms))
            if let e = evaluate(p, derivatives: false), e.cost < cost {
              best = p
              cost = e.cost
            }
          }
          if let d = diameter(sample) { trial((sizeScale / d - base.z) / dt) }
          for line in lines {
            let dr = r - line.ray
            let dd = simd_length_squared(dr)
            guard dd > 1e-6 else { continue }
            trial(simd_dot(dr, line.b - b) / dd)
          }
          lines.append((r, b))
        }
      }
      return best
    }

    /// The ball stays at rest until impact. Cauchy loss limits the influence
    /// of occlusions. Diameter is a separate, weaker cue because a blurred
    /// ball often has a reliable center and an inflated apparent size.
    func evaluate(_ p: Parameters, derivatives: Bool) -> Equations? {
      let v = V3(p.x, p.y, p.z)
      guard simd_length(v) < 125, (-20...10).contains(p.w) else { return nil }
      var e = Equations()
      for sample in data {
        let dt = max(0, sample.time - p.w * 0.001)
        let q = space.rest + v * dt + gravity * (0.5 * dt * dt)
        guard q.z > 2 * space.radius else { return nil }
        let x = space.fx * q.x / q.z, y = -space.fy * q.y / q.z
        let dx = sample.pixel.x - space.cx - x, dy = sample.pixel.y - space.cy - y
        let r2 = (dx * dx + dy * dy) / 4
        let weight = sample.confidence
        e.cost += weight * log1p(r2)
        func jacobian(_ j: V3) -> Parameters {
          let dw = -0.001 * simd_dot(j, v + dt * gravity)
          return Parameters(dt * j, dw)
        }
        if derivatives && dt > 0 {
          let w = weight / (1 + r2)
          e.add(jacobian(V3(space.fx, 0, -x) / q.z), dx, w)
          e.add(jacobian(V3(0, -space.fy, -y) / q.z), dy, w)
        }
        if let d = diameter(sample) {
          let expected = sizeScale / q.z
          let error = d - expected
          let scale = max(2.5, 0.15 * d)
          let s2 = error * error / (scale * scale)
          e.cost += 0.5 * weight * log1p(s2)
          if derivatives && dt > 0 {
            let w = 2 * weight / (scale * scale * (1 + s2))
            e.add(jacobian(V3(0, 0, -expected / q.z)), error, w)
          }
        }
      }
      return e
    }

    func refine(_ seed: Parameters) -> Parameters {
      var p = seed
      var damping = 0.001
      for _ in 0..<24 {
        guard let e = evaluate(p, derivatives: true) else { break }
        var h = e.normal
        for i in 0..<4 { h[i][i] += damping * max(1e-6, h[i][i]) }
        let step = h.inverse * e.rhs
        if simd_length(step) < 1e-6 { break }
        if let next = evaluate(p + step, derivatives: false), next.cost < e.cost {
          p += step
          damping = max(1e-8, damping * 0.25)
        } else {
          damping *= 10
        }
      }
      return p
    }

    /// Propagate the full covariance, including depth correlations, through
    /// the speed, elevation and azimuth gradients. An unknown target still
    /// precludes reporting target-relative direction. A fixed yaw offset
    /// does not change the local derivative.
    func launchSigma(_ v: V3, _ covariance: simd_double4x4, _ noise: Double) -> LaunchSigma? {
      let up = simd_normalize(space.up), speed = simd_length(v)
      let rise = simd_dot(v, up)
      let flat = v - up * rise, run = simd_length(flat)
      guard run > 0.001 else { return nil }
      func sigma(_ gradient: V3) -> Double {
        let j = Parameters(gradient, 0)
        return noise * sqrt(simd_dot(j, covariance * j))
      }
      let speedError = sigma(v / speed)
      let elevation = sigma((up * run - flat * (rise / run)) / (speed * speed)) * 180 / .pi
      let direction = sigma(simd_cross(up, flat) / (run * run)) * 180 / .pi
      guard speedError.isFinite, elevation.isFinite, direction.isFinite else { return nil }
      return LaunchSigma(speedMPS: speedError, elevationDegrees: elevation, directionDegrees: direction)
    }

    /// Estimate precision only on tracks long enough to predict withheld
    /// centers from two disjoint sets. The shorter-track prior of 0.65 px
    /// stays in force if either interleaved fit lacks support. A single
    /// end-point outlier cannot establish subpixel precision for the burst.
    func predictionNoise(rms: Double) -> Double {
      let prior = max(0.65, rms / sqrt(2))
      guard data.count >= 12, let first = data.first, let last = data.last,
        last.time - first.time >= 0.045 else { return prior }
      let span = last.time - first.time
      var worst = 0.0
      for parity in 0...1 {
        var training = [SwingObservation](), validation = [SwingObservation]()
        for (i, sample) in data.enumerated() {
          if i % 2 == parity { training.append(sample) } else { validation.append(sample) }
        }
        let subfit = Solver(space: space, data: training)
        // Reseed independently. A lone late point beyond the end of a
        // short cluster cannot supply both folds with a long baseline.
        guard let start = training.first, let end = training.last,
          end.time - start.time >= 0.75 * span, let seed = subfit.seed()
        else { return prior }
        let q = subfit.refine(seed)
        let v = V3(q.x, q.y, q.z)
        var sum = 0.0
        for sample in validation {
          let dt = sample.time - q.w * 0.001
          let point = space.rest + dt * v + (0.5 * dt * dt) * gravity
          guard dt > 0, let expected = space.project(point) else { return prior }
          let error = sample.pixel.distance(expected)
          sum += error * error
        }
        worst = max(worst, sqrt(sum / (2 * Double(validation.count))))
      }
      // Bound noise below by one-pixel uniform quantization and by residual
      // error after spending four degrees of freedom on the full fit.
      let n = Double(data.count)
      return max(1.0 / sqrt(12.0), rms * sqrt(n / (2 * n - 4)), worst)
    }

    func result(_ p: Parameters) -> Assessment {
      let velocity = V3(p.x, p.y, p.z), speed = simd_length(velocity)
      let impact = p.w * 0.001
      // A solution pinned to the timing search boundary is unresolved.
      guard p.w > -20, p.w < 10 else { return Assessment(.timing) }
      guard (0.8...115).contains(speed) else { return Assessment(.noConsensus) }
      var points = [SwingPoint](), support = [SwingObservation]()
      var weight = 0.0, square = 0.0, sizes = 0, moving = 0, tooSmall = 0, tooLarge = 0
      for sample in data where sample.time > impact {
        moving += 1
        let dt = sample.time - impact
        let q = space.rest + velocity * dt + gravity * (0.5 * dt * dt)
        guard let pixel = space.project(q) else { continue }
        let error = sample.pixel.distance(pixel)
        guard error <= 4 else { continue }
        guard simd_dot(q - space.origin, space.up) >= space.radius - 0.02 else { return Assessment(.belowSurface) }
        points.append(SwingPoint(time: sample.time, position: q, pixel: sample.pixel,
          confidence: sample.confidence))
        support.append(sample)
        weight += sample.confidence
        square += sample.confidence * error * error
        if let d = diameter(sample) {
          let difference = d - sizeScale / q.z, tolerance = max(2.5, 0.15 * d)
          if difference > tolerance { tooLarge += 1 }
          else if difference < -tolerance { tooSmall += 1 }
          else { sizes += 1 }
        }
      }
      guard points.count >= 4, points.count * 3 >= 2 * moving,
        let first = points.first, let last = points.last, weight >= 1.8
      else { return Assessment(.noConsensus) }
      guard first.time - impact <= 0.022 else { return Assessment(.timing) }
      guard last.time - first.time >= 0.008, first.pixel.distance(last.pixel) >= 5
      else { return Assessment(.insufficientSpan) }

      // Use the undamped information from supported frames only. Marginalize
      // over launch time and the other velocity components. A low pixel error
      // by itself is insufficient when depth and timing trade off.
      let rms = sqrt(square / weight)
      let supported = Solver(space: space, data: support)
      guard rms <= 2.5, let e = supported.evaluate(p, derivatives: true)
      else { return Assessment(.noConsensus) }
      let covariance = e.normal.inverse
      let noise = supported.predictionNoise(rms: rms)
      let sigma = V3(sqrt(covariance[0][0]), sqrt(covariance[1][1]), sqrt(covariance[2][2])) * noise
      let timeSigma = 0.001 * noise * sqrt(covariance[3][3])
      guard simd_length(sigma) <= max(2.5, 0.25 * speed) else { return Assessment(.depth) }
      guard timeSigma <= 0.0025 else { return Assessment(.timing) }
      let measured = sizes + tooSmall + tooLarge
      let conflict = measured >= 5 && max(tooSmall, tooLarge) * 5 >= measured * 4
      var track = AirborneTrack(points: points, velocity: velocity, impactTime: impact, residualPixels: rms,
        velocitySigma: sigma, impactSigmaSeconds: timeSigma, diameterCount: sizes,
        launchSigma: launchSigma(velocity, covariance, noise))
      if conflict { track.scaleConflict = true }
      return Assessment(track: track)
    }
  }
}
