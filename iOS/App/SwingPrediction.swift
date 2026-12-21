import Foundation

/// Optional second reading for portrait replay. Stored scores and launches are immutable.
struct SwingPrediction: Codable {
  let values: [Double]
  let support: Int
  let rangeEstimate: [Double]?

  static func estimate(
    result: PortraitAnalysis, geometry: PortraitGeometry, motion: SwingMotion, times: [Double]
  ) -> Self? {
    guard !result.measurementWithheld, result.foam == nil, result.clubFromLaunch == true,
      let trace = result.clubApproach, let first = result.track.first, first.count >= 4,
      let burst = try? PortraitMovie.window(at: result.frame, times: times),
      let nominal = motion.nominal, abs(nominal - times[result.frame]) < 0.00002,
      let head = SwingDelivery.predict(approach: trace, geometry: geometry)
    else { return nil }
    let samples = zip(times[burst].prefix(5), trace.points).map { time, point in
      (time, Pixel(point.x + Double(geometry.offset[0]), point.y + Double(geometry.offset[1])))
    }
    let support = confirmations(motion, samples: samples, diameter: first[3])
    guard support >= 2 else { return nil }
    return combine(base: result.values, history: result.historyV1, head: head, support: support)
  }

  /// Count actual video frames whose grip and shaft agree with the tracked
  /// approach. These signals share pixels and are not independent witnesses.
  static func confirmations(
    _ motion: SwingMotion, samples: [(Double, Pixel)], diameter: Double
  ) -> Int {
    guard let impact = motion.contact, let nominal = motion.nominal,
      abs(impact.seconds - nominal) <= 2.0 / 240,
      (4...24).contains(diameter), samples.count == 5,
      let last = samples.last, last.0 < impact.seconds,
      zip(samples, samples.dropFirst()).allSatisfy({ abs(($1.0 - $0.0) * 240 - 1) <= 0.05 })
    else { return 0 }
    var count = 0
    for (time, head) in samples {
      guard let frame = motion.frame(at: time), abs(frame.time - time) < 0.00002,
        let grip = frame.pose?.grip, let shaft = frame.shaft
      else { continue }
      let x = shaft.top.x - shaft.bottom.x, y = shaft.top.y - shaft.bottom.y
      let length = hypot(x, y)
      guard length >= 3 * diameter else { continue }
      func distanceToLine(_ p: Pixel) -> Double {
        abs((p.x - shaft.bottom.x) * y - (p.y - shaft.bottom.y) * x) / length
      }
      // Allow for the offset between the center and the hosel, and both
      // hands bracketing the grip. A line pointing away from the hands fails.
      if distanceToLine(head) <= 1.5 * diameter, distanceToLine(grip) <= 2.1 * diameter,
        shaft.top.distance(grip) < shaft.bottom.distance(grip),
        shaft.bottom.distance(head) < shaft.top.distance(head) {
        count += 1
      }
    }
    return count
  }

  /// Seven club-only estimates and a separate, optional launch-conditioned
  /// prior. Limit changes in the same units as the portrait residual study.
  static func combine(base: [Double], history: [Double]?, head: [Double], support: Int) -> Self? {
    guard (2...5).contains(support), base.count == 12, head.count == 7,
      base.allSatisfy(\.isFinite), head.allSatisfy(\.isFinite),
      (0...300).contains(base[0]), base[0] > 0, base[3] > 0, head[0] > 0,
      (0...30000).contains(base[10]) else { return nil }
    var values = base
    func adjust(_ index: Int, _ target: Double, _ limit: Double) {
      values[index] += min(limit, max(-limit, target - base[index]))
    }
    // Depth is weakly observed. Never substitute the head network's speed,
    // path or loft directly. Its strongest evidence is for angle of attack.
    // Weight the clipped correction by three quarters. The blend
    // comes from the synthetic development set, before the test replay.
    adjust(7, head[4], 5)
    adjust(8, head[5], 8)
    for i in [7, 8] { values[i] = base[i] + 0.75 * (values[i] - base[i]) }

    // A spin-loft adjustment did not transfer from simulation to phone video.
    // Keep every launch and spin value in the motion-only result. Earlier
    // range shots offer a separate estimate only when the speeds agree.
    let motion = values
    var rangeEstimate: [Double]?
    if let h = history, h.count == 12, h.allSatisfy(\.isFinite),
      h.prefix(3).elementsEqual(base.prefix(3)), h[3] > 0, (0...30000).contains(h[10]),
      abs(h[3] - head[0]) <= max(10, 0.2 * h[3])
    {
      adjust(3, h[3], 12)
      adjust(4, h[4], 7)
      adjust(10, h[10], 1800)
      rangeEstimate = values
    }
    return Self(values: motion, support: support, rangeEstimate: rangeEstimate)
  }
}
