import Accelerate
import CoreVideo
import Foundation
import simd

// Retain small native-resolution patches only for the active flight.
struct BallPatch {
  let detection: Detection
  let diameter: Double
  let u, v: Double
  let gray: [Float]
  static let side = 112
  init?(_ buffer: CVPixelBuffer, _ hit: Detection) {
    let width = CVPixelBufferGetWidth(buffer)
    let height = CVPixelBufferGetHeight(buffer)
    guard width >= 1920, width * 9 == height * 16,
      CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA
    else { return nil }
    let scale = Double(width) / 960
    let x = (hit.pixel.x + 0.5) * scale - 0.5
    let y = (hit.pixel.y + 0.5) * scale - 0.5
    let left = Int((x - 55.5).rounded())
    let top = Int((y - 55.5).rounded())
    guard left >= 0, top >= 0, left + 112 <= width, top + 112 <= height else { return nil }
    detection = hit
    diameter = hit.diameter * scale
    u = x - Double(left)
    v = y - Double(top)
    guard CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    var image = [Float](repeating: 0, count: 112 * 112)
    for j in 0..<112 {
      let row = bytes.advanced(by: (top + j) * stride + left * 4)
      for i in 0..<112 {
        let k = i * 4
        image[j * 112 + i] =
          (0.114 * Float(row[k]) + 0.587 * Float(row[k + 1]) + 0.299 * Float(row[k + 2])).rounded()
      }
    }
    gray = image
  }

  func texture() -> [Float] {
    let sigma = max(0.8, diameter * 0.06)
    let half = Int((4 * sigma).rounded())
    let weights = (-half...half).map { Float(exp(-Double($0 * $0) / (2 * sigma * sigma))) }
    let norm = weights.reduce(0, +)
    let kernel = weights.map { $0 / norm }
    var tmp = gray
    var output = gray
    for y in 0..<112 {
      for x in half..<(112 - half) {
        let i = y * 112 + x
        var sum: Float = 0
        for k in kernel.indices { sum += kernel[k] * gray[i + k - half] }
        tmp[i] = sum
      }
    }
    for y in half..<(112 - half) {
      for x in 0..<112 {
        let i = y * 112 + x
        var sum: Float = 0
        for k in kernel.indices { sum += kernel[k] * tmp[i + (k - half) * 112] }
        output[i] = sum - gray[i]
      }
    }
    return output
  }
}

enum RotationFit {
  static let columns = 72, rows = 9, tilts = 31, rates = 95
  static let block = columns * rows
  static let stride = block * tilts

  static func normals(_ launch: Launch, _ pose: Pose) -> [V3] {
    let a = launch.elevation * Double.pi / 180
    let b = launch.direction * Double.pi / 180
    let forward = (cos(b) * pose.forward + sin(b) * pose.right) * cos(a) + pose.up * sin(a)
    let right = simd_normalize(simd_cross(pose.up, forward))
    let up = simd_cross(forward, right)
    var map = [V3]()
    for i in 0..<tilts {
      let t = Double(i * 3 - 45) * Double.pi / 180
      let axis = up * sin(t) - right * cos(t)
      let across = simd_cross(axis, forward)
      for j in 0..<rows {
        let z = Double(j - 4) * 0.215
        for k in 0..<columns {
          let l = Double(k) * Double.pi / 36
          let ring = forward * cos(l) + across * sin(l)
          map.append(axis * z + ring * sqrt(1 - z * z))
        }
      }
    }
    return map
  }

  // Map surface texture onto trial latitude bands. Rotation then becomes a shift.
  static func unwrap(_ patch: BallPatch, _ setup: Calibration, _ sphere: [V3]) -> [Float] {
    let view = simd_normalize(setup.ray(patch.detection.pixel))
    let x = simd_normalize(simd_cross(setup.up, view))
    let y = simd_cross(x, view)
    let detail = patch.texture()
    var map = [Float](repeating: 0, count: stride)
    for i in sphere.indices {
      let n = sphere[i]
      let depth = -simd_dot(n, view)
      if depth <= 0.39 { continue }
      let px = patch.u + simd_dot(n, x) * patch.diameter / 2
      let py = patch.v + simd_dot(n, y) * patch.diameter / 2
      let ix = Int(px)
      let iy = Int(py)
      guard (0..<111).contains(ix), (0..<111).contains(iy) else { continue }
      let dx = Float(px - Double(ix))
      let dy = Float(py - Double(iy))
      let k = iy * 112 + ix
      let top = detail[k] * (1 - dx) + detail[k + 1] * dx
      let bottom = detail[k + 112] * (1 - dx) + detail[k + 113] * dx
      map[i] = (top * (1 - dy) + bottom * dy) * Float(min(1, (depth - 0.39) * 4))
    }
    return map
  }

  static func correlate(_ lhs: [Float], _ rhs: [Float]) -> [Float] {
    var out = [Float](repeating: 0, count: tilts * columns)
    lhs.withUnsafeBufferPointer { l in
      rhs.withUnsafeBufferPointer { r in
        guard let a = l.baseAddress, let b = r.baseAddress else { return }
        for i in 0..<tilts {
          for shift in 0..<columns {
            var total: Float = 0
            for j in 0..<rows {
              let k = i * block + j * columns
              var first: Float = 0
              var second: Float = 0
              vDSP_dotpr(a + k, 1, b + k + shift, 1, &first, vDSP_Length(columns - shift))
              if shift > 0 {
                vDSP_dotpr(a + k + columns - shift, 1, b + k, 1, &second, vDSP_Length(shift))
              }
              total += first + second
            }
            out[i * columns + shift] = total / Float(block)
          }
        }
      }
    }
    return out
  }

  static func votes(
    _ input: [BallPatch], launch: Launch, setup: Calibration, ranker: SpinModels.Ranker
  ) -> [SpinVote?] {
    guard let pose = try? setup.solve() else { return [] }
    let patches = Array(
      input.filter { $0.detection.time - launch.impactSeconds >= 0.8 / 240 }.prefix(12))
    guard patches.count >= 8, patches.allSatisfy({ (8...90).contains($0.diameter) }) else {
      return []
    }
    let times = patches.map { $0.detection.time }
    let gaps = zip(times, times.dropFirst()).map { $1 - $0 }
    // Do not promote aliased 120 fps observations to optical measurements.
    guard gaps.allSatisfy({ $0 > 0.002 && $0 < 0.013 }), gaps.sorted()[gaps.count / 2] < 0.006
    else { return [] }
    let sphere = normals(launch, pose)
    let maps = patches.map { unwrap($0, setup, sphere) }
    let powers = maps.map { m in Double(vDSP.meanSquare(m)) }
    var pair = [Int: [Float]]()
    for i in maps.indices {
      for j in (i + 1)..<min(i + 7, maps.count) {
        pair[i * 16 + j] = correlate(maps[i], maps[j])
      }
    }
    return (0...(maps.count - 7)).map { start in
      let power = powers[start..<(start + 7)].reduce(0, +) / 7
      guard power > 0.0025 else { return nil }
      var bands = [[Double]](repeating: [Double](repeating: 0, count: tilts * rates), count: 6)
      for lag in 1...6 {
        for i in start..<(start + 7 - lag) {
          let j = i + lag
          guard let corr = pair[i * 16 + j] else { return nil }
          for r in 0..<rates {
            let shift = (times[j] - times[i]) * Double(600 + 100 * r) * 1.2
            let l = Int(shift)
            let w = shift - Double(l)
            for t in 0..<tilts {
              let a = Double(corr[t * columns + l % columns])
              let b = Double(corr[t * columns + (l + 1) % columns])
              bands[lag - 1][t * rates + r] += (a * (1 - w) + b * w) / (power * 6)
            }
          }
        }
      }
      let median = patches[start..<(start + 7)].map { $0.diameter }.sorted()[3]
      return peak(bands, power: power, diameter: median, ranker: ranker)
    }
  }

  // Vertex of the parabola through three adjacent scores, in grid steps.
  static func offset(_ left: Double, _ center: Double, _ right: Double) -> Double {
    let curvature = 2 * center - left - right
    guard curvature.isFinite, curvature > 1e-9 else { return 0 }
    return max(-0.5, min(0.5, (right - left) * 0.5 / curvature))
  }

  static func peak(_ bands: [[Double]], power: Double, diameter: Double, ranker: SpinModels.Ranker)
    -> SpinVote?
  {
    let sums = (0..<(tilts * rates)).map { i in bands.reduce(0.0) { $0 + $1[i] } }
    let mean = sums.reduce(0, +) / Double(sums.count)
    let spread = sqrt(sums.reduce(0.0) { $0 + ($1 - mean) * ($1 - mean) } / Double(sums.count))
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
    var best: SpinVote?
    for i in peaks.prefix(16) {
      let v = sums[i]
      let hints =
        [v, v - sums[top], v - second, v / (spread + 0.001), log(power) / 2, 7, 1, diameter]
        + bands.map { $0[i] }
      let score = ranker.score(hints)
      if score > (best?.score ?? -1) {
        let r = i % rates, t = i / rates
        let rpm = Double(600 + 100 * r), angle = Double(3 * t - 45)
        let dr = r > 0 && r + 1 < rates ? offset(sums[i - 1], v, sums[i + 1]) : 0
        let dt = t > 0 && t + 1 < tilts ? offset(sums[i - rates], v, sums[i + rates]) : 0
        best = SpinVote(rpm: rpm, axis: angle, score: score,
          fineRPM: rpm + 100 * dr, fineAxis: angle + 3 * dt)
      }
    }
    return best
  }
}
