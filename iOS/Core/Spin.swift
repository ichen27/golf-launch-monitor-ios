import Foundation

struct SpinReading: Codable, Equatable {
  enum Source: String, Codable { case optical, estimated, unavailable }
  let source: Source
  let rpm: Double?
  let axisDegrees: Double?
  let reason: String
  static func none(_ reason: String) -> Self {
    .init(source: .unavailable, rpm: nil, axisDegrees: nil, reason: reason)
  }
}

struct SpinModels: Decodable {
  let version: Int
  let lower, upper: [Double]
  let trees: [[Node]]
  struct Node: Decodable {
    let feature, left, right: Int
    let threshold, back, side: Double
  }
  struct Layer: Decodable {
    let weights: [[Double]]
    let bias: [Double]
    func run(_ x: [Double], activate: Bool) -> [Double] {
      guard weights.count == bias.count, weights.allSatisfy({ $0.count == x.count }) else {
        return []
      }
      return zip(weights, bias).map { row, base in
        var y = base
        for i in x.indices { y += x[i] * row[i] }
        return activate ? y / (1 + exp(-y)) : y
      }
    }
  }
  // Deprecated. The historical correlation experiment is retained for replay
  // research only. No ranker can be decoded from a current model.
  struct Ranker {
    let mean, scale: [Double]
    let layers: [Layer]
    func score(_ hints: [Double]) -> Double {
      guard mean.count == hints.count, scale.count == hints.count, layers.count == 3 else {
        return 0
      }
      var x = hints.indices.map { (hints[$0] - mean[$0]) / scale[$0] }
      for (i, layer) in layers.enumerated() {
        x = layer.run(x, activate: i < 2)
        if x.isEmpty { return 0 }
      }
      guard x.count == 1, x[0].isFinite else { return 0 }
      return 1 / (1 + exp(-x[0]))
    }
  }
  private enum CodingKeys: String, CodingKey {
    case version, trainingSource = "training_source", lower, upper, trees, optical, curriculum
  }

  init(from decoder: Decoder) throws {
    let data = try decoder.container(keyedBy: CodingKeys.self)
    version = try data.decode(Int.self, forKey: .version)
    guard version == 2, !data.contains(.optical), !data.contains(.curriculum),
      try data.decode(String.self, forKey: .trainingSource) == "trackman-real-only-v1"
    else {
      throw DecodingError.dataCorruptedError(
        forKey: .version, in: data, debugDescription: "Expected the real-only spin prior.")
    }
    lower = try data.decode([Double].self, forKey: .lower)
    upper = try data.decode([Double].self, forKey: .upper)
    trees = try data.decode([[Node]].self, forKey: .trees)
  }

  static let current: SpinModels? = {
    guard let data = try? Data(contentsOf: Assets.file("SpinModels.json")),
      let models = try? JSONDecoder().decode(SpinModels.self, from: data)
    else { return nil }
    return models
  }()

  func estimate(_ launch: Launch) -> SpinReading? {
    let x = [launch.mph, launch.elevation, launch.direction]
    guard lower.count == 3, upper.count == 3, trees.count == 120,
      x.indices.allSatisfy({ x[$0] >= lower[$0] && x[$0] <= upper[$0] })
    else { return nil }
    var back = 0.0
    var side = 0.0
    for tree in trees {
      var index = 0
      while true {
        guard tree.indices.contains(index) else { return nil }
        let node = tree[index]
        if node.feature == -2 {
          back += node.back
          side += node.side
          break
        }
        guard x.indices.contains(node.feature), node.left > index, node.right > index else {
          return nil
        }
        index = Double(Float(x[node.feature])) <= node.threshold ? node.left : node.right
      }
    }
    let rate = hypot(back, side) / Double(trees.count)
    guard rate.isFinite, rate > 0 else { return nil }
    return .init(
      source: .estimated, rpm: rate, axisDegrees: atan2(side, back) * 180 / Double.pi,
      reason: "Based on similar launches. Spin and shot shape are uncertain.")
  }
}

struct SpinVote {
  let rpm, axis, score: Double
  // Retain the original bins for all confidence and agreement checks.
  var fineRPM: Double?
  var fineAxis: Double?
  func close(to other: SpinVote, rpmLimit: Double = 250, axisLimit: Double = 6) -> Bool {
    abs(rpm - other.rpm) <= rpmLimit && abs(axis - other.axis) <= axisLimit
  }
}

enum AutomaticSpin {
  static func optical(_ windows: [SpinVote?]) -> SpinReading? {
    guard let first = windows.first ?? nil, first.score >= 0.7 else { return nil }
    let votes = windows.compactMap { $0 }.filter {
      $0.rpm.isFinite && $0.axis.isFinite && $0.score.isFinite
    }
    let strong = votes.filter { $0.score >= 0.7 }
    guard strong.count >= 2 else { return nil }
    var cluster = [SpinVote]()
    for v in strong {
      let matching = strong.filter { $0.close(to: v) }
      if matching.count > cluster.count { cluster = matching }
    }
    guard cluster.count > strong.count / 2 else { return nil }
    func median(_ x: [Double]) -> Double {
      let a = x.sorted()
      return (a[(a.count - 1) / 2] + a[a.count / 2]) / 2
    }
    let mid = SpinVote(
      rpm: median(cluster.map { $0.rpm }), axis: median(cluster.map { $0.axis }), score: 1)
    guard first.close(to: mid),
      !votes.contains(where: {
        $0.score >= 0.5 && !$0.close(to: mid, rpmLimit: 1000, axisLimit: 12)
      })
    else { return nil }
    return .init(
      source: .optical, rpm: median(cluster.map { $0.fineRPM ?? $0.rpm }),
      axisDegrees: median(cluster.map { $0.fineAxis ?? $0.axis }),
      reason: "Experimental · rotation agreed across multiple frame windows.")
  }

  static func resolve(
    launch: Launch?, foam: PracticeBall?, windows: [SpinVote?], models: SpinModels?,
    opticalOnly: Bool = false
  ) -> SpinReading {
    guard let launch else { return .none("No reliable launch.") }
    if let match = optical(windows) { return match }
    if foam != nil {
      return .none("Foam rotation was unclear.")
    }
    if opticalOnly { return .none("Marked ball · rotation unclear. Launch saved without scoring.") }
    guard let models else { return .none("Spin models are unavailable.") }
    return models.estimate(launch)
      ?? .none("Launch outside the spin estimate range.")
  }
}
