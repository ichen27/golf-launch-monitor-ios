import Foundation
import simd

struct Detection: Codable {
  var pixel: Pixel
  var diameter: Double
  var time: Double
  var probability: Double
}

struct Launch: Codable {
  let mph, elevation, direction, impactSeconds, medianPixelError: Double
}

enum Estimator {
  // Search impact time in frame units and velocity in SI. Fitting position
  // and apparent diameter together helps constrain depth from one view.
  static func fit(_ points: [Detection], _ setup: Calibration) -> Launch? {
    if let fit = solve(points, setup) { return fit }
    // A rebound or obstruction can invalidate the later track. Retry once
    // with a fixed launch window, requiring a well-sampled initial segment.
    guard let start = points.first?.time, let end = points.last?.time, end - start > 0.08 else {
      return nil
    }
    let initial = Array(points.prefix { $0.time - start <= 0.075 })
    guard initial.count >= 10, let last = initial.last, last.time - start >= 0.04 else {
      return nil
    }
    return solve(initial, setup)
  }

  private static func solve(_ points: [Detection], _ setup: Calibration) -> Launch? {
    guard points.count >= 5, let pose = try? setup.solve(), pose.sensitivity <= 2,
      zip(points, points.dropFirst()).allSatisfy({ $0.time < $1.time && $1.time - $0.time < 0.03 })
    else { return nil }
    let originTime = points[0].time
    func errors(_ q: SIMD4<Double>) -> [Double] {
      let velocity = pose.forward * q.x + pose.right * q.y + pose.up * q.z
      let speed = simd_length(velocity)
      var out = [Double]()
      for p in points {
        let dt = p.time - originTime + q.w / 240
        let travel =
          setup.foam?.travelTime(speed: speed, dt: dt) ?? (dt / (1 + 0.0025 * speed * dt))
        let xyz = pose.center + velocity * travel - pose.up * (4.903325 * dt * dt)
        let uv = setup.project(xyz)
        out += [
          uv.x - p.pixel.x, uv.y - p.pixel.y,
          0.55 * (2 * setup.ballRadius * setup.focal / xyz.z - p.diameter),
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
        let w = 1 / sqrt(1 + r[i] * r[i])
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
    guard (15...205).contains(speed), abs(az) < 30, (0.1...60).contains(elevation),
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
