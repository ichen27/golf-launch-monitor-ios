import Accelerate
import Foundation
import simd

/// Independent rotation diagnostic for 240 fps, upright, half-resolution trail-arm footage.
/// A weak, ambiguous or unmarked burst must never replace the contact estimate.
enum PortraitOptical {
  private typealias Vector = SIMD3<Double>
  private static let columns = 72, rows = 9, tilts = 31, rates = 95
  private static let mapSize = columns * rows * tilts
  private static let gridSize = tilts * rates

  private struct Model: Decodable {
    let version: String
    let weights: [Double]
    let bias, threshold: Double
  }

  private static func sphere(_ launch: [Double]) -> [Vector] {
    let pitch = launch[1] * .pi / 180
    let yaw = launch[2] * .pi / 180
    let forward = Vector(cos(yaw) * cos(pitch), sin(yaw) * cos(pitch), sin(pitch))
    let right = Vector(-sin(yaw), cos(yaw), 0)
    let up = simd_cross(forward, right)
    var surface = [Vector]()
    surface.reserveCapacity(mapSize)
    for t in 0..<tilts {
      let angle = Double(t * 3 - 45) * .pi / 180
      let axis = up * sin(angle) - right * cos(angle)
      let across = simd_cross(axis, forward)
      for j in 0..<rows {
        let h = Double(j - 4) * 0.215
        for k in 0..<columns {
          let a = Double(k) * 2 * .pi / Double(columns)
          let ring = forward * cos(a) + across * sin(a)
          surface.append(axis * h + ring * sqrt(1 - h * h))
        }
      }
    }
    return surface
  }

  private static func texture(_ frame: [UInt8], _ hit: [Double], _ sphere: [Vector]) -> [Double] {
    let x = hit[1]
    let y = hit[2]
    let radius = hit[3] / 2
    // Approximate rays for the supported -3 degree trail-arm station, nominal
    // address at row 146 of a right-aligned 464 x 192 crop in 540 x 960.
    let pitch = -3.0 * Double.pi / 180
    let front = Vector(cos(pitch), 0, sin(pitch))
    let up = Vector(-sin(pitch), 0, cos(pitch))
    let view = simd_normalize(front * 677.27 + Vector(0, x - 193.5, 0) + up * (340 - y))
    let ex = simd_normalize(simd_cross(Vector(0, 0, 1), view))
    let ey = simd_cross(ex, view)
    let x0 = Int(x) - 9
    let y0 = Int(y) - 9
    var detail = [Double](repeating: 0, count: 19 * 19)
    for j in 0..<19 {
      for i in 0..<19 {
        let k = (j + y0) * 464 + i + x0
        let sum = Int(frame[k - 1]) + Int(frame[k + 1]) + Int(frame[k - 464]) + Int(frame[k + 464])
        detail[j * 19 + i] = max(0, Double(sum) * 0.25 - Double(frame[k]))
      }
    }
    var values = [Double](repeating: 0, count: mapSize)
    var weights = values
    var sum = 0.0
    var count = 0.0
    for i in sphere.indices {
      let normal = sphere[i]
      let weight = min(1, (-simd_dot(normal, view) - 0.4) * 6)
      if weight <= 0 { continue }
      let u = simd_dot(normal, ex) * radius + x - Double(x0)
      let v = simd_dot(normal, ey) * radius + y - Double(y0)
      let a = Int(u)
      let b = Int(v)
      let k = 19 * b + a
      let du = u - Double(a)
      let dv = v - Double(b)
      let top = detail[k] * (1 - du) + detail[k + 1] * du
      let bottom = detail[k + 19] * (1 - du) + detail[k + 20] * du
      values[i] = (top * (1 - dv) + bottom * dv) * weight
      weights[i] = weight
      sum += values[i]
      count += weight
    }
    // Remove overlap bias. Otherwise even uncorrelated dark dots favor 600 rpm.
    let mean = sum / max(1, count)
    for i in values.indices { values[i] -= weights[i] * mean }
    return values
  }

  /// Correlate each latitude ring circularly. Repeating the right hand ring
  /// makes every shift a single contiguous dot product.
  private static func correlate(_ lhs: [Double], _ rhs: [Double]) -> [Double] {
    var shifted = [Double](repeating: 0, count: mapSize * 2)
    for k in 0..<mapSize {
      let start = k - k % columns
      shifted[start + k] = rhs[k]
      shifted[start + k + columns] = rhs[k]
    }
    var out = [Double](repeating: 0, count: columns * tilts)
    lhs.withUnsafeBufferPointer { left in
      shifted.withUnsafeBufferPointer { right in
        guard let a = left.baseAddress, let b = right.baseAddress else { return }
        for t in 0..<tilts {
          for j in 0..<rows {
            let k = (t * rows + j) * columns
            for shift in 0..<columns {
              var dot = 0.0
              vDSP_dotprD(a + k, 1, b + 2 * k + shift, 1, &dot, vDSP_Length(columns))
              out[t * columns + shift] += dot
            }
          }
        }
      }
    }
    return out
  }

  private static func score(
    _ maps: [[Double]], _ times: [Double], _ power: Double, _ diameter: Double, _ model: Model
  ) -> [Double]? {
    let n = maps.count
    var bands = [[Double]](repeating: [Double](repeating: 0, count: gridSize), count: 6)
    var stationary = [Double](repeating: 0, count: 6)
    let norm = Double(columns * rows) * power * power
    for lag in 1..<n {
      for i in 0..<(n - lag) {
        let corr = correlate(maps[i], maps[i + lag])
        for t in 0..<tilts {
          stationary[lag - 1] += corr[t * columns] / (norm * Double(tilts * (n - lag)))
        }
        for r in 0..<rates {
          let delta = (times[i + lag] - times[i]) * Double(600 + r * 100) * 1.2
          let first = Int(delta)
          let fraction = delta - Double(first)
          for t in 0..<tilts {
            let lo = corr[t * columns + first % columns]
            let hi = corr[t * columns + (first + 1) % columns]
            bands[lag - 1][t * rates + r] += (lo + fraction * (hi - lo)) / (norm * Double(n - 1))
          }
        }
      }
    }
    let sums = (0..<gridSize).map { i in bands.reduce(0.0) { $0 + $1[i] } }
    let mean = sums.reduce(0, +) / Double(gridSize)
    let variance = sums.reduce(0.0) { $0 + ($1 - mean) * ($1 - mean) } / Double(gridSize)
    let spread = sqrt(variance) + 0.001
    var peaks = [Int]()
    search: for i in sums.indices {
      let t = i / rates
      let r = i % rates
      for j in max(0, t - 1)...min(tilts - 1, t + 1) {
        for k in max(0, r - 2)...min(rates - 1, r + 2) {
          if sums[j * rates + k] > sums[i] { continue search }
        }
      }
      peaks.append(i)
    }
    peaks.sort { sums[$0] > sums[$1] }
    guard let top = peaks.first else { return nil }
    let second = peaks.count > 1 ? sums[peaks[1]] : 0
    var best = -Double.infinity
    var winner = top
    for i in peaks.prefix(8) {
      let t = i / rates
      let r = i % rates
      let v = sums[i]
      let vertical = (0..<tilts).reduce(0.0) { $0 + sums[$1 * rates + r] } / Double(tilts)
      let horizontal = (0..<rates).reduce(0.0) { $0 + sums[t * rates + $1] } / Double(rates)
      var hints: [Double] = [
        v, v - sums[top], v - second, (v - mean) / spread,
        log(power), Double(n), diameter, r == 0 ? 1 : 0, t == 0 || t == tilts - 1 ? 1 : 0,
        (v - vertical) / spread, (v - horizontal) / spread,
        (v - sums[max(0, t - 3) * rates + r]) / spread,
        (v - sums[min(tilts - 1, t + 3) * rates + r]) / spread,
        stationary[0], stationary.reduce(0, +) / 6,
      ]
      let lags = bands.map { $0[i] }
      hints += lags + lags.sorted()
      let value = zip(hints, model.weights).reduce(model.bias) { $0 + $1.0 * $1.1 }
      if value > best {
        best = value
        winner = i
      }
    }
    let quality = 1 / (1 + exp(-min(50, max(-50, best))))
    guard quality >= model.threshold else { return nil }
    return [Double(600 + 100 * (winner % rates)), Double(3 * (winner / rates) - 45), quality]
  }

  static func estimate(frames: [[UInt8]], track: [[Double]], launch: [Double], scan: Double)
    throws -> [Double]?
  {
    guard frames.count == 16, frames.allSatisfy({ $0.count == 464 * 192 }),
      launch.count == 3, launch.allSatisfy({ $0.isFinite }), launch[0] > 0,
      abs(launch[1]) <= 90, abs(launch[2]) <= 180,
      (0...1.0 / 240).contains(scan), track.count <= frames.count
    else { return nil }
    var last = -1.0
    var selected = [[Double]]()
    for row in track {
      guard row.count == 5, row.allSatisfy({ $0.isFinite }), row[0] > last,
        row[0] < 16, row[0] == floor(row[0])
      else { return nil }
      last = row[0]
      if selected.count < 7, row[0] >= 6, (0.18...1).contains(row[4]),
        (11..<453).contains(row[1]), (11..<181).contains(row[2]), (6...14).contains(row[3])
      {
        selected.append(row)
      }
    }
    guard selected.count >= 5, selected[0][2] - selected[selected.count - 1][2] >= 8,
      zip(selected, selected.dropFirst()).allSatisfy({ $1[0] - $0[0] <= 2 }),
      let url = Bundle.main.resourceURL?.appendingPathComponent("Portrait/Optical.json")
    else { return nil }
    let model = try JSONDecoder().decode(Model.self, from: Data(contentsOf: url))
    guard model.version == "portrait-optical-1", model.weights.count == 27,
      model.weights.allSatisfy({ $0.isFinite }), model.bias.isFinite,
      model.threshold > 0, model.threshold <= 1
    else { return nil }
    let surface = sphere(launch)
    let maps = selected.map { texture(frames[Int($0[0])], $0, surface) }
    let energy = maps.reduce(0.0) { $0 + vDSP.meanSquare($1) }
    let power = sqrt(energy / Double(maps.count))
    guard power >= 1.2 else { return nil }
    let times = selected.map { $0[0] / 240 - $0[1] * scan / 540 }
    let diameter = selected.reduce(0.0) { $0 + $1[3] } / Double(maps.count)
    return score(maps, times, power, diameter, model)
  }
}
