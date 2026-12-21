import Foundation

/// An experimental, review-only classifier. Neither a flight fit nor a
/// pre-existing strike decision is an input. Both models are fit offline.
struct BehindVideoModel: Decodable, Sendable {
  enum Verdict: String, Codable, Sendable { case likelyHit, unlikelyHit, unclear }

  struct Head: Decodable, Sendable {
    let version: Int
    let mean, scale, weights: [Double]
    let bias: Double

    var valid: Bool {
      version == 1 && mean.count == 8 && scale.count == 8 && weights.count == 8
        && (mean + scale + weights + [bias]).allSatisfy(\.isFinite)
        && scale.allSatisfy { $0 >= 0.05 }
    }

    func score(_ x: [Double]) -> Double? {
      guard valid, x.count == 8, x.allSatisfy(\.isFinite) else { return nil }
      var logit = bias
      for i in x.indices {
        logit += weights[i] * min(3, max(-3, (x[i] - mean[i]) / scale[i]))
      }
      return logit.isFinite ? 1 / (1 + exp(-logit)) : nil
    }
  }

  let crop, fusion: Head

  static func load(_ url: URL) -> Self? {
    guard let data = try? Data(contentsOf: url), data.count <= 8192,
      let model = try? JSONDecoder().decode(Self.self, from: data),
      model.crop.valid, model.fusion.valid
    else { return nil }
    return model
  }

  static let bundled: Self? = Bundle.main.resourceURL.flatMap {
    load($0.appendingPathComponent("Portrait/BehindVideo.json"))
  }

  /// Compare the compact object with its surroundings through a 16-exposure
  /// window. A stationary ball can vanish briefly when a club covers it.
  static func cropFeatures(_ frames: [[UInt8]]) -> [Double]? {
    guard frames.count == 16, frames.allSatisfy({ $0.count == 192 * 192 * 3 }),
      let mark = RTXTrigger.locate(frames[2])
    else { return nil }
    var core = [Int]()
    var ring = [Int]()
    let r = mark.radius
    for dy in -15...15 {
      for dx in -15...15 {
        let d = dx * dx + dy * dy
        let index = 3 * ((mark.y + dy) * 192 + mark.x + dx)
        if 4 * d <= 3 * r * r { core.append(index) }
        if d > (r + 3) * (r + 3), d <= (r + 7) * (r + 7) { ring.append(index) }
      }
    }
    func signal(_ bytes: [UInt8], _ offsets: [Int]) -> Double {
      var sum = 0
      for i in offsets {
        sum += Int(bytes[i]) + Int(bytes[i + 1]) + Int(bytes[i + 2])
      }
      return Double(sum) / (765 * Double(offsets.count))
    }
    let disk = frames.map { signal($0, core) }
    let surround = frames.map { signal($0, ring) }
    let contrast = zip(disk, surround).map { $0 - $1 }
    let rest = contrast[0...3].reduce(0, +) / 4
    let base = disk[0...3].reduce(0, +) / 4
    let background = surround[0...3].reduce(0, +) / 4
    let end = 11...15
    return [
      rest,
      (0...5).map { abs(disk[$0] - base) }.max() ?? 0,
      (6...10).map { abs(disk[$0] - base) }.max() ?? 0,
      end.map { abs(disk[$0] - base) }.min() ?? 0,
      end.map { abs(surround[$0] - background) }.max() ?? 0,
      end.map { rest - contrast[$0] }.min() ?? 0,
      contrast[end].reduce(0, +) / 5,
      end.map { abs(contrast[$0] - contrast[$0 - 1]) }.reduce(0, +) / 5,
    ]
  }

  /// Combine the crop score and local color changes with grip and stance
  /// measurements. Missing grip observations never stand in for a high arc.
  static func fusionFeatures(
    poses: [SwingBody?], features: [Double], crop: Head
  ) -> [Double]? {
    guard poses.count == BehindSwingMotion.offsets.count, let ball = crop.score(features)
    else { return nil }
    let body = poses.map(BehindSwingMotion.Pose.init)
    let samples = body.compactMap { $0 }
    guard samples.count >= 3, let base = samples.first else { return nil }
    func heights(_ range: ClosedRange<Int>) -> [Double] {
      body[range].compactMap { $0?.lift }.sorted()
    }
    let back = heights(0...3)
    let low = heights(4...6)
    let finish = heights(7...10)
    let pass = low.isEmpty ? 0 : low[low.count / 2]
    func arc(_ lifts: [Double]) -> Double {
      guard !low.isEmpty, !lifts.isEmpty else { return 0 }
      return lifts[lifts.count / 2] - pass
    }
    let drift = samples.map { $0.hip.distance(base.hip) / base.stature }.max() ?? 0
    return [
      ball, features[3], features[5], arc(back), arc(finish), drift,
      Double(back.count + low.count + finish.count) / 11,
      Double(samples.filter(\.separateHands).count) / Double(samples.count),
    ]
  }

  static func pass(_ frames: [RTXInference.Frame], impact: Double) -> [[UInt8]] {
    guard impact > 0, let k = RTXInference.window(frames.map(\.time), impact: impact)
    else { return [] }
    return frames[(k - 7)...(k + 8)].map(\.rgb)
  }

  func predict(poses: [SwingBody?], frames: [[UInt8]]) -> Verdict {
    guard let features = Self.cropFeatures(frames),
      let sequence = Self.fusionFeatures(poses: poses, features: features, crop: crop),
      let score = fusion.score(sequence)
    else { return .unclear }
    if score >= 0.70 { return .likelyHit }
    if score <= 0.30 { return .unlikelyHit }
    return .unclear
  }
}
