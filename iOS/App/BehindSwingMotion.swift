import AVFoundation
import Foundation

/// Motion only. A practice swing has the same arc as a strike. Neither the
/// simulator display nor the ball, club type or launch result enters this test.
enum BehindSwingMotion {
  enum Evidence: String, Codable, Sendable { case swing, noSwing, unknown }

  // Sample a wide backswing, the low pass and the finish. The reference is
  // the automatic camera marker in movie seconds, not a fitted contact time.
  static let offsets = [-0.60, -0.45, -0.32, -0.22, -0.085, -0.025, 0.035, 0.15, 0.27, 0.40, 0.54]

  static func assess(movie: URL, impact: Double) async -> Evidence {
    classify(await samples(movie: movie, impact: impact))
  }

  /// Preserve missing poses at their scheduled slots. An empty sequence
  /// means the movie, marker or sample window was unusable.
  static func samples(movie: URL, impact: Double) async -> [SwingBody?] {
    guard !Task.isCancelled, movie.isFileURL, impact.isFinite, impact >= 0.60 else {
      return []
    }
    do {
      let asset = AVURLAsset(url: movie)
      guard let track = try await asset.loadTracks(withMediaType: .video).first else {
        return []
      }
      let turn = try await track.load(.preferredTransform)
      guard turn.a == 0, turn.b == 1, turn.c == -1, turn.d == 0 else { return [] }
      let range = try await track.load(.timeRange)
      guard range.start.seconds.isFinite, range.duration.seconds >= impact + 0.54 else {
        return []
      }
      let start = range.start.seconds
      let poses = try await worker.read(asset, track, at: start + impact)
      guard !Task.isCancelled, poses.count == offsets.count else { return [] }
      return poses
    } catch {
      return []
    }
  }

  /// Keep sequential decoding and Vision requests off the camera and main
  /// actors, with at most one active decode. Never retain a full movie.
  private static let worker = Worker()
  private actor Worker {
    func read(_ asset: AVAsset, _ track: AVAssetTrack, at marker: Double) throws -> [SwingBody?] {
      try Task.checkCancellation()
      let reader = try AVAssetReader(asset: asset)
      let output = AVAssetReaderTrackOutput(
        track: track,
        outputSettings: [
          kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        ])
      output.alwaysCopiesSampleData = false
      guard reader.canAdd(output) else { return [] }
      reader.add(output)
      reader.timeRange = CMTimeRange(
        start: CMTime(seconds: marker - 0.61, preferredTimescale: 60000),
        duration: CMTime(seconds: 1.18, preferredTimescale: 60000))
      guard reader.startReading() else { return [] }
      defer { reader.cancelReading() }
      let detector = SwingBodyReader()
      var poses = [SwingBody?]()
      while poses.count < offsets.count, let frame = output.copyNextSampleBuffer() {
        try Task.checkCancellation()
        let delta = frame.presentationTimeStamp.seconds - marker - offsets[poses.count]
        if delta < -0.002 { continue }
        // Decline missing windows rather than sliding the entire pose sequence.
        guard abs(delta) < 0.012, let image = frame.imageBuffer else { return [] }
        poses.append(try autoreleasepool { try detector.detect(image, address: nil) })
      }
      return poses
    }
  }

  struct Pose {
    let hip: Pixel
    let stature: Double
    let lift: Double?
    let separateHands: Bool

    init?(_ body: SwingBody?) {
      guard let body else { return nil }
      func center(_ name: String) -> Pixel? {
        let a = body.joints["left" + name]
        let b = body.joints["right" + name]
        guard let a, let b else { return a ?? b }
        return Pixel((a.x + b.x) / 2, (a.y + b.y) / 2)
      }
      guard let hip = center("Hip"), let ankle = center("Ankle"),
        let shoulder = center("Shoulder"), ankle.y - shoulder.y >= 220
      else { return nil }
      self.hip = hip
      let height = ankle.y - shoulder.y
      stature = height
      lift = body.grip.map { (hip.y - $0.y) / height }
      separateHands =
        body.joints["leftWrist"] != nil && body.joints["rightWrist"] != nil
        && body.grip == nil
    }
  }

  /// Measure the hand arc relative to the golfer, independent of handedness.
  /// A hidden wrist or a single bad pose should never establish a swing.
  static func classify(_ poses: [SwingBody?]) -> Evidence {
    guard poses.count == offsets.count else { return .unknown }
    let samples = poses.map(Pose.init)
    let back = samples[0...3].compactMap { $0 }
    let low = samples[4...6].compactMap { $0 }
    let finish = samples[7...10].compactMap { $0 }
    let phases = [back, low, finish]
    guard phases.allSatisfy({ $0.count >= 2 }) else { return .unknown }
    // A one-handed retrieval with both wrists repeatedly visible far apart.
    if phases.allSatisfy({ $0.filter(\.separateHands).count >= 2 }) { return .noSwing }
    let heights = phases.map { $0.compactMap(\.lift).sorted() }
    guard heights.allSatisfy({ $0.count >= 2 }) else { return .unknown }
    let pass = heights[1][1]
    let top = heights[0][heights[0].count - 2]
    let through = heights[2][heights[2].count - 2]
    // Require a relatively stationary stance into the pass. Allow the golfer
    // to transfer weight in the finish. Moving out of view is inconclusive.
    let base = low[0]
    guard (back + low).allSatisfy({ $0.hip.distance(base.hip) < base.stature * 0.24 }),
      finish.allSatisfy({ $0.hip.distance(base.hip) < base.stature * 0.42 })
    else { return .unknown }
    // Fractions of shoulder-to-ankle height accommodate a short chip. Require
    // two observations in each phase, including two low hands near the marker.
    if pass < 0.18, top - pass > 0.11, through - pass > 0.08, top + through - 2 * pass > 0.28 {
      return .swing
    }
    let visible = heights.flatMap { $0 }
    if visible.count >= 8, let highest = visible.max(), let lowest = visible.min(),
      highest < 0.20, highest - lowest < 0.12
    {
      return .noSwing
    }
    return .unknown
  }
}
