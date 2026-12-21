import Foundation

/// Local appearance of the ball during a pass. An obstruction can also change
/// these pixels, so this cue alone cannot establish a swing or an outgoing ball.
enum BehindContact {
  struct Evidence: Codable, Equatable, Sendable {
    let atMarker: Double
    let nextFrame: Double
    let threshold: Double

    /// Relative to the saved marker. Never shifts the launch fit or movie clock.
    var firstSupportingFrameOffset: Int? {
      guard (0...1).contains(atMarker), (0...1).contains(nextFrame),
        threshold > 0, threshold <= 1 else { return nil }
      if atMarker >= threshold { return 0 }
      return nextFrame >= threshold ? 1 : nil
    }

    var supported: Bool { firstSupportingFrameOffset != nil }
  }

  /// Only for automatic Behind captures. Impact is measured from the first
  /// recorded frame, anchor in unrotated 960 × 540 sensor coordinates.
  static func assess(
    movie: URL, anchor: Pixel, impact: Double, directory: URL? = RTXPack.directory
  ) async -> Evidence? {
    guard !Task.isCancelled, let directory,
      let model = try? RTXRegistration(directory: directory, view: "behind"),
      let frames = await RTXInference.shared.burst(
        movie, view: "behind", anchor: anchor, impact: impact),
      !Task.isCancelled
    else { return nil }
    return evidence(
      frames: frames, impact: impact, threshold: model.threshold, probability: model.probability)
  }

  /// The last stationary observation may precede contact by one tick. Require
  /// both complete, adjacent windows at native cadence. Missing video is not
  /// evidence against a shot, and a later peak cannot rescue a rejected pair.
  static func evidence(
    frames: [RTXInference.Frame], impact: Double, threshold: Double,
    probability: ([[UInt8]]) -> Double?
  ) -> Evidence? {
    let times = frames.map(\.time)
    guard impact > 0, threshold > 0, threshold <= 1,
      let k = RTXInference.window(times, impact: impact),
      RTXInference.window(times, impact: times[k + 1]) == k + 1,
      let first = probability(frames[(k - 7)...(k + 8)].map(\.rgb)),
      let second = probability(frames[(k - 6)...(k + 9)].map(\.rgb)),
      (0...1).contains(first), (0...1).contains(second)
    else { return nil }
    return Evidence(atMarker: first, nextFrame: second, threshold: threshold)
  }
}
