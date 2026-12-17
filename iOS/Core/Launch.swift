import Foundation
import simd

struct Detection: Codable {
  var pixel: Pixel
  var diameter: Double
  var time: Double
  var probability: Double
  // PrecisionNet absolute error scales in x, y and diameter pixels.
  var pixelErrors: SIMD3<Double>?
}

struct Launch: Codable {
  let mph, elevation, direction, impactSeconds, medianPixelError: Double
}

// Replay-only midpoint integration in forward/right/up coordinates. The
// camera cannot identify wind or texture, so use still air and the midpoint
// surface prior in flight.FoamAir. Spin is an explicit input, never a label.
struct FoamBurst {
  let ball: PracticeBall
  let rpm, tilt: Double

  func positions(_ velocity: V3, times: [Double]) -> [V3] {
    let radius = ball.diameterMM / 2000
    let scale = 0.5 * 1.184 * Double.pi * radius * radius / (ball.grams / 1000)
    let heading = atan2(velocity.y, velocity.x)
    let right = V3(-sin(heading), cos(heading), 0)
    let forward = velocity / max(1e-7, simd_length(velocity))
    let angle = tilt * Double.pi / 180
    let axis = simd_cross(forward, right) * sin(angle) - right * cos(angle)
    let surface = rpm * Double.pi / 30 * radius
    func acceleration(_ v: V3, _ t: Double) -> V3 {
      let speed = max(1e-7, simd_length(v))
      let ratio = min(0.6, surface * exp(-0.24 * t) / speed)
      let re = speed * 2 * radius / 1.5e-5
      let drag = 0.48 - 0.18 / (1 + pow(97500 / re, 4)) + 0.08 * ratio
      let lift = 0.9 * ratio / (1 + 3 * ratio)
      return (simd_cross(axis, v) * lift - v * drag) * (scale * speed) - V3(0, 0, 9.80665)
    }
    var p = V3.zero
    var v = velocity
    var time = 0.0
    return times.map { target in
      // Fixed substeps avoid a discontinuity in the solver's time derivative.
      while time < target {
        let h = min(1.0 / 960, target - time)
        let mid = v + acceleration(v, time) * (0.5 * h)
        p += mid * h
        v += acceleration(mid, time + h * 0.5) * h
        time += h
      }
      return p
    }
  }
}

enum Estimator {
  // Search impact time in frame units and velocity in SI. Fitting position
  // and apparent diameter together helps constrain depth from one view.
  static func fit(_ points: [Detection], _ setup: Calibration) -> Launch? {
    fit(points, setup, burst: nil)
  }

  // With no optical reading, probe three backspin scenarios. A spread
  // wider than twice the launch benchmark tolerance makes the refit
  // ambiguous. This is a sensitivity check, not a spin measurement.
  static func stableFoamFit(_ points: [Detection], _ setup: Calibration) -> Launch? {
    guard let mid = fitFoam(points, setup, rpm: 4000, tilt: 0),
      let low = fitFoam(points, setup, rpm: 0, tilt: 0),
      let high = fitFoam(points, setup, rpm: 8000, tilt: 0)
    else { return nil }
    let trials = [low, mid, high]
    for (key, tolerance) in [(\Launch.mph, 6.0), (\Launch.elevation, 3), (\Launch.direction, 3)] {
      let values = trials.map { $0[keyPath: key] }
      guard let lo = values.min(), let hi = values.max(), hi - lo <= tolerance else { return nil }
    }
    return mid
  }

  static func fitFoam(_ points: [Detection], _ setup: Calibration, rpm: Double, tilt: Double)
    -> Launch?
  {
    guard let ball = setup.foam, ball.isValid, (0...16000).contains(rpm), abs(tilt) <= 180,
      let first = points.first, let last = points.last, last.time - first.time <= 0.25
    else { return nil }
    return fit(points, setup, burst: FoamBurst(ball: ball, rpm: rpm, tilt: tilt))
  }

  private static func fit(_ points: [Detection], _ setup: Calibration, burst: FoamBurst?) -> Launch?
  {
    if let fit = solve(points, setup, burst: burst) { return fit }
    // A rebound or obstruction can invalidate the later track. Retry once
    // with a fixed launch window, requiring a well-sampled initial segment.
    guard let start = points.first?.time, let end = points.last?.time, end - start > 0.08 else {
      return nil
    }
    let initial = Array(points.prefix { $0.time - start <= 0.075 })
    guard initial.count >= 10, let last = initial.last, last.time - start >= 0.04 else {
      return nil
    }
    return solve(initial, setup, burst: burst)
  }

  // Blurred streaks can have a precise center but an unreliable diameter.
  static func fitCenters(_ points: [Detection], _ setup: Calibration) -> Launch? {
    guard setup.foam == nil, let first = points.first, let last = points.last,
      (0.015...0.09).contains(last.time - first.time)
    else { return nil }
    return solve(points, setup, burst: nil, centersOnly: true)
  }

  private static func solve(_ points: [Detection], _ setup: Calibration, burst: FoamBurst?,
    centersOnly: Bool = false) -> Launch?
  {
    guard points.count >= 5, let pose = try? setup.solve(), pose.sensitivity <= 2,
      zip(points, points.dropFirst()).allSatisfy({ $0.time < $1.time && $1.time - $0.time < 0.03 })
    else { return nil }
    let originTime = points[0].time
    func errors(_ q: SIMD4<Double>) -> [Double] {
      let velocity = pose.forward * q.x + pose.right * q.y + pose.up * q.z
      let speed = simd_length(velocity)
      let horizontal = max(1e-6, hypot(q.x, q.y))
      let liftAxis = pose.up * horizontal - (pose.forward * q.x + pose.right * q.y) * (q.z / horizontal)
      let drag = 0.23 + 0.12 / (1 + pow(speed / 32, 6))
      let lift = 0.25 / (1 + pow(speed / 65, 3))
      let forceScale = 0.5 * 1.184 * Double.pi * radius * radius / 0.04593
      let accel = (liftAxis * lift - velocity * drag) * (forceScale * speed) - pose.up * 9.80665
      var out = [Double]()
      let path = burst?.positions(
        V3(q.x, q.y, q.z), times: points.map { $0.time - originTime + q.w / 240 })
      for (index, p) in points.enumerated() {
        let xyz: V3
        if let offset = path?[index] {
          xyz = pose.center + pose.forward * offset.x + pose.right * offset.y + pose.up * offset.z
        } else if centersOnly {
          let dt = p.time - originTime + q.w / 240
          xyz = pose.center + dt * (velocity + accel * (0.5 * dt))
        } else {
          let dt = p.time - originTime + q.w / 240
          let travel =
            setup.foam?.travelTime(speed: speed, dt: dt) ?? (dt / (1 + 0.0025 * speed * dt))
          xyz = pose.center + velocity * travel - pose.up * (4.903325 * dt * dt)
        }
        let uv = setup.project(xyz)
        out += [
          uv.x - p.pixel.x, uv.y - p.pixel.y,
          centersOnly ? 0 : 0.55 * (2 * setup.ballRadius * setup.focal / xyz.z - p.diameter),
        ]
      }
      return out
    }
    var q = SIMD4<Double>(42, 0, 13, 1)
    for _ in 0..<22 {
      let r = errors(q)
      var columns = [[Double]]()
      for k in 0..<4 {
        var other = q
        other[k] += 0.0001
        columns.append(zip(errors(other), r).map { ($0 - $1) * 10000 })
      }
      var a = matrix_identity_double4x4 * 0.0001
      var b = SIMD4<Double>.zero
      for i in r.indices {
        let row = SIMD4(columns[0][i], columns[1][i], columns[2][i], columns[3][i])
        let w = 1 / sqrt((centersOnly ? 0.4225 : 1) + r[i] * r[i])
        for k in 0..<4 { a[k] += row * (row[k] * w) }
        b += row * (r[i] * w)
      }
      let change = a.inverse * b
      q -= change
      q.w = max(0, min(10, q.w))
      if simd_length(change) < 0.00001 { break }
    }
    let speed = sqrt(q.x * q.x + q.y * q.y + q.z * q.z) / 0.44704
    let az = atan2(q.y, q.x) * 180 / Double.pi
    let elevation = atan2(q.z, hypot(q.x, q.y)) * 180 / Double.pi
    let e = errors(q)
    let distances = points.indices.map { hypot(e[3 * $0], e[3 * $0 + 1]) }.sorted()
    let median = distances[points.count / 2]
    let sizeErrors = points.indices.map { abs(e[3 * $0 + 2]) / 0.55 }.sorted()
    // Below the old 15 mph floor a few pixels of jitter can resemble a
    // launch. Require a longer, clean, independently observed flight.
    if centersOnly && (median > 1.5 || q.w > 6 || q.w == 0) { return nil }
    if speed < 15 {
      guard let first = points.first, let last = points.last, points.count >= 10,
        last.time - first.time >= 0.035, last.pixel.distance(first.pixel) >= 22,
        median < 1.5, sizeErrors[points.count / 2] < 2,
        (setup.portraitFoam == true
          ? last.pixel.x < first.pixel.x - 8 : last.pixel.y < first.pixel.y - 8)
      else { return nil }
    }
    guard (3...205).contains(speed), abs(az) < 30, (0.1...60).contains(elevation),
      median < 2.5, sizeErrors[points.count / 2] < 2.5, q.w < 10, originTime >= q.w / 240
    else { return nil }
    return Launch(
      mph: speed, elevation: elevation, direction: az, impactSeconds: originTime - q.w / 240,
      medianPixelError: median)
  }
}

struct Tracker {
  var rest: Pixel
  var seenRest = false
  var path = [Detection]()
  var best = [Detection]()
  private var background = [Pixel]()
  init(rest: Pixel) { self.rest = rest }
  mutating func observe(_ detections: [Detection], at time: Double) {
    if let last = path.last, time - last.time > 0.025 { path = [] }
    if detections.contains(where: { $0.pixel.distance(rest) < 6 }) {
      seenRest = true
      // Remember off-tee objects while the ball is stationary. A bright
      // speck must not claim the first point of a new flight.
      if path.isEmpty {
        background = detections.map(\.pixel).filter { $0.distance(rest) > 7 }
        return
      }
    }
    guard seenRest else { return }
    for d in detections.sorted(by: { $0.probability > $1.probability }) {
      let p = d.pixel
      let length = p.distance(rest)
      guard length > 7, p.y < rest.y - 2 else { continue }
      if let last = path.last {
        let l = last.pixel
        let gap = (d.time - last.time) * 240
        let area = (l.x - rest.x) * (p.y - rest.y) - (l.y - rest.y) * (p.x - rest.x)
        guard gap > 0, gap < 6, length > l.distance(rest) + 1, p.y < l.y + 2,
          abs(area) < 6 * length,
          p.distance(l) < 180 * gap, d.diameter < last.diameter + 4
        else { continue }
        if path.count >= 2 {
          let before = path[path.count - 2]
          let ratio = (d.time - last.time) / (last.time - before.time)
          let predicted = Pixel(
            l.x + (l.x - before.pixel.x) * ratio, l.y + (l.y - before.pixel.y) * ratio)
          guard
            p.distance(predicted) < max(10, 0.3 * l.distance(before.pixel) * ratio) * max(1, gap)
          else { continue }
        }
      } else if length > 300 || background.contains(where: { $0.distance(p) < 6 }) {
        continue
      }
      path.append(d)
      if path.count > best.count { best = path }
      break
    }
  }
}
