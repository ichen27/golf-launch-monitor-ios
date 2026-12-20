import Foundation

/// A private, launch-conditioned prior from earlier seven irons. Neither the
/// calibration nor its inputs contain spin. Units are mph, degrees and mm.
struct IronCalibration {
  let modelID: String
  private let samples: [Sample]

  private struct Export: Decodable {
    let version: Int
    let modelID: String
    let samples: [[Double?]]
  }

  private struct Sample {
    let side, height, attack, gap, elevation: Double
    let inverseSmash, loftDelta: Double?

    init?(_ row: [Double?]) {
      guard row.count == 7, let side = row[0], let height = row[1],
        let attack = row[2], let gap = row[3], let elevation = row[4],
        abs(side) <= 80, abs(height) <= 50, abs(attack) <= 30,
        (0...90).contains(gap), (-10...80).contains(elevation)
      else { return nil }
      if let x = row[5], !(1 / 1.65 < x && x < 1.25) { return nil }
      if let x = row[6], !(0 < x && x < 14) { return nil }
      self.side = side
      self.height = height
      self.attack = attack
      self.gap = gap
      self.elevation = elevation
      inverseSmash = row[5]
      loftDelta = row[6]
    }
  }

  static let bundled: IronCalibration? = {
    let url = Assets.file("../Experimental/IronCalibration.json")
    guard let data = try? Data(contentsOf: url) else { return nil }
    return load(data)
  }()

  static func load(_ data: Data) -> IronCalibration? {
    // The build checks the fingerprint. Reject incompatible shapes even if
    // the profile was copied directly into a local development bundle.
    guard data.count <= 512_000, let model = try? JSONDecoder().decode(Export.self, from: data),
      model.version == 1, model.modelID.utf8.count == 64,
      model.modelID.allSatisfy({ $0.isHexDigit }), (12...2048).contains(model.samples.count)
    else { return nil }
    let samples = model.samples.compactMap(Sample.init)
    guard samples.count == model.samples.count else { return nil }
    return Self(modelID: model.modelID, samples: samples)
  }

  /// Head order matches SharedImpact delivery. Preserve path, attack, face
  /// and heel/toe. Only the original optical evidence should move heel/toe.
  func refine(_ head: [Double], mph: Double, elevation: Double, behind: Bool) -> [Double]? {
    guard head.count == 7, head.allSatisfy(\.isFinite), 0 < mph, mph <= 200,
      (-10..<80).contains(elevation), (15...135).contains(head[0]), abs(head[1]) <= 20,
      (-15...12).contains(head[2]), abs(head[3]) <= 20, (4...67).contains(head[4]),
      abs(head[5]) <= 32, abs(head[6]) <= 17, hypot(head[5] / 32, head[6] / 17) <= 1.04
    else { return nil }

    // Same kernel, per-field masks and weighted medians as vision.iron_history.
    func cost(_ distance: Double, _ width: Double) -> Double {
      let d = distance / width
      return min(9, d * d)
    }
    let gap = abs(head[3] - head[1])
    let weights = samples.map { sample -> Double in
      let face = cost(sample.side - head[5], 12) + cost(sample.height - head[6], 7)
      let angles = cost(sample.attack - head[2], 2.5) + cost(sample.gap - gap, 5)
      return exp(-0.5 * (face + angles + cost(sample.elevation - elevation, 6)))
    }

    var result = head
    func adjust(_ index: Int, limit: Double, range: ClosedRange<Double>,
      _ estimate: (Sample) -> Double?
    ) {
      var pairs: [(value: Double, weight: Double)] = []
      var sum = 0.0, sumSquared = 0.0
      for (sample, w) in zip(samples, weights) {
        guard let value = estimate(sample) else { continue }
        pairs.append((value, w))
        sum += w
        sumSquared += w * w
      }
      guard pairs.count >= 5 else { return }
      let support = sum * sum / sumSquared
      // Behind reuses launch in its underlying club estimate.
      let gain = (behind ? 0.5 : 2.0 / 3.0) * min(1, support / 10)
      pairs.sort { $0.value < $1.value }
      var cumulative = 0.0
      for (value, w) in pairs {
        cumulative += w
        if cumulative >= sum * 0.5 {
          let delta = max(-limit, min(limit, value - head[index]))
          result[index] = max(range.lowerBound, min(range.upperBound, head[index] + gain * delta))
          return
        }
      }
    }
    adjust(0, limit: 8, range: 15...135) { $0.inverseSmash.map { $0 * mph } }
    adjust(4, limit: 4, range: 4...67) { $0.loftDelta.map { $0 + elevation } }
    adjust(6, limit: 8, range: -17...17) { $0.height }

    // Stop the entire correction at the face instead of independently
    // clipping height and retaining a speed and loft for a different hit.
    if hypot(result[5] / 32, result[6] / 17) > 1.04 {
      var low = 0.0, high = 1.0
      for _ in 0..<40 {
        let mid = (low + high) / 2
        let y = head[6] + mid * (result[6] - head[6])
        if hypot(head[5] / 32, y / 17) <= 1.04 { low = mid } else { high = mid }
      }
      for i in [0, 4, 6] { result[i] = head[i] + low * (result[i] - head[i]) }
    }
    return result
  }
}
