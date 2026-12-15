import CoreVideo
import Foundation

/// A rigid upright edge scanned in both directions. Its observed horizontal
/// skew equals a static tilt plus image velocity times signed frame readout.
struct SensorSweep {
  struct Edge {
    let time, x, skew: Double
    let polarity: Int
  }
  var edges = [Edge]()

  mutating func sample(_ pixel: CVPixelBuffer, at time: Double) {
    guard CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(pixel) else { return }
    let w = CVPixelBufferGetWidth(pixel), h = CVPixelBufferGetHeight(pixel)
    guard w >= 320, h >= 180 else { return }
    var points = [Double]()
    var sign = 0
    for i in 2...8 {
      let line = bytes.advanced(by: h * i / 10 * CVPixelBufferGetBytesPerRow(pixel))
        .assumingMemoryBound(to: UInt8.self)
      func level(_ x: Int) -> Double { Double(line[4 * x + 1]) }
      let span = w / 3..<(w * 2 / 3)
      var best = 0, peak = 0.0
      for x in span {
        let delta = level(x + 4) - level(x - 4)
        if abs(delta) > abs(peak) { best = x; peak = delta }
      }
      let polarity = peak > 0 ? 1 : -1
      guard abs(peak) > 75, sign == 0 || polarity == sign, best > 12, best < w - 12
      else { return }
      sign = polarity
      var moment = 0.0, weight = 0.0
      for x in (best - 10)...(best + 10) {
        let v = max(0, Double(sign) * (level(x + 1) - level(x - 1)) - 3)
        moment += Double(x) * v
        weight += v
      }
      guard weight > 100 else { return }
      points.append(moment / weight)
    }
    let center = points.reduce(0, +) / 7
    let skew = (0..<7).reduce(0.0) { $0 + Double($1 - 3) * points[$1] } / 2.8
    guard abs(skew) < Double(w) * 0.08 else { return }
    for i in 0..<7 where abs(points[i] - center - skew * Double(i - 3) / 10) > 1.5 { return }
    let scale = 1920 / Double(w)
    edges.append(.init(time: time, x: center * scale, skew: skew * scale, polarity: sign))
  }

  func estimate(limit: Double) -> Double? {
    guard edges.count >= 32, limit > 0 else { return nil }
    var bins = [Int: [(v: Double, tilt: Double)]]()
    for i in 1..<(edges.count - 1) {
      let a = edges[i - 1], b = edges[i], c = edges[i + 1]
      guard a.polarity == b.polarity, b.polarity == c.polarity,
        b.time > a.time, c.time > b.time, c.time - a.time <= 3.2 * limit
      else { continue }
      let v = (c.x - a.x) / (c.time - a.time)
      guard (700...5000).contains(abs(v)),
        abs((b.x - a.x) / (b.time - a.time) - v) < 0.2 * abs(v) else { continue }
      bins[Int(b.x / 80) * b.polarity, default: []].append((v, b.skew))
    }
    func median(_ values: [Double]) -> Double { values.sorted()[values.count / 2] }
    var readings = [Double]()
    for bin in bins.values {
      let left = bin.filter { $0.v < 0 }, right = bin.filter { $0.v > 0 }
      guard left.count >= 5, right.count >= 5 else { continue }
      let dv = median(right.map(\.v)) - median(left.map(\.v))
      let dt = (median(right.map(\.tilt)) - median(left.map(\.tilt))) / dv
      let intercepts = bin.map { $0.tilt - dt * $0.v }
      let offset = median(intercepts)
      guard median(intercepts.map { abs($0 - offset) }) < 0.65 else { continue }
      readings.append(dt)
    }
    guard readings.count >= 4 else { return nil }
    let result = median(readings)
    guard abs(result) <= limit + 0.00008,
      readings.allSatisfy({ abs($0 - result) <= 0.00028 }) else { return nil }
    return min(limit, max(-limit, result))
  }
}
