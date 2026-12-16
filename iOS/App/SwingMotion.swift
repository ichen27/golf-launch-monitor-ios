import AVFoundation
import Foundation

/// Replay measurements in upright 540 × 960 coordinates. No result here is
/// an input to the launch solver, shot archive or game.
struct SwingMotion: Codable {
  struct Frame: Codable {
    let time: Double
    let pose: SwingBody?
    let shaft: SwingShaft?
    let handSpeed: Double?
  }

  let frames: [Frame]
  let nominal: Double
  let contact: SwingImpact?
  let reference: SwingShaft?
  let poseError: Bool

  /// Require three consistent shaft observations at setup to show the
  /// projected plane guide. A single camera cannot recover the true 3D plane.
  static func reference(in samples: [Frame], before limit: Double) -> SwingShaft? {
    for i in samples.indices where i >= 2 && samples[i].time < limit {
      let trio = samples[(i - 2)...i]
      guard let first = trio.first, let line = first.shaft,
        samples[i].time - first.time <= 0.105,
        trio.allSatisfy({ frame in
          guard let other = frame.shaft, frame.pose?.grip != nil else { return false }
          return abs(line.tilt - other.tilt) < 5 && line.bottom.distance(other.bottom) < 16
            && line.top.distance(other.top) < 30
        })
      else { continue }
      return samples[i - 1].shaft
    }
    return nil
  }

  /// Jump to an actual camera frame. The fitted contact time can fall
  /// between two frames, and the video player displays the earlier frame.
  var reviewTime: Double {
    guard let contact, let sample = frames.min(by: {
      abs($0.time - contact.seconds) < abs($1.time - contact.seconds)
    }), abs(sample.time - contact.seconds) <= contact.uncertainty else { return nominal }
    return sample.time
  }

  /// Near contact, never show the next pose before its image is on screen.
  /// Allow rounding to the player's 60 kHz time base.
  func frame(at time: Double) -> Frame? {
    guard time.isFinite else { return nil }
    if abs(time - nominal) < 0.04 {
      guard let sample = frames.last(where: { $0.time <= time + 0.00001 }),
        time - sample.time < 0.0043 else { return nil }
      return sample
    }
    guard let best = frames.min(by: { abs($0.time - time) < abs($1.time - time) }),
      abs(best.time - time) <= 0.022 else { return nil }
    return best
  }

  /// Keep the original full-rate ball and club trace between pose samples.
  func traceTime(at time: Double) -> Double {
    guard abs(time - nominal) < 0.04 else { return time }
    return frame(at: time)?.time ?? time
  }

  func step(from time: Double, forward: Bool) -> Double? {
    let anchor = frame(at: time)?.time ?? time
    if forward { return frames.first { $0.time > anchor + 0.00001 }?.time }
    return frames.last { $0.time < anchor - 0.00001 }?.time
  }

  /// Sample the swing every ten frames and every frame near contact.
  static func schedule(times: [Double], impact: Int) -> [Int] {
    guard times.indices.contains(impact), times.allSatisfy({ $0.isFinite && $0 >= 0 }),
      zip(times, times.dropFirst()).allSatisfy({ $0 < $1 })
    else { return [] }
    return times.indices.filter { i in
      let dt = times[i] - times[impact]
      return (-1.65...0.48).contains(dt) && ((i - impact) % 10 == 0 || abs(i - impact) <= 8)
    }
  }

  static func read(
    clip: FullSwingClip, impact: Int, address: Pixel, ballDiameter: Double,
    ball: [(time: Double, point: Pixel)], club: [ClubTrack.Sample]
  ) async throws -> Self {
    guard let times = clip.clock?.seconds, clip.viewpoint == .trailArm,
      clip.capture.fps == 240, (0..<540).contains(address.x), (0..<960).contains(address.y)
    else { throw Issue("A timed portrait recording is required.") }
    let indices = schedule(times: times, impact: impact)
    guard let start = indices.first, let end = indices.last, indices.count >= 3
    else { throw Issue("The swing clock is incomplete.") }
    let nominal = times[impact]
    let head = club.filter { !$0.interpolated && $0.time.isFinite }
    let strike = head.filter { !$0.takeaway && abs($0.time - nominal) < 0.06 }
    let contact = SwingImpact.estimate(
      ball: ball, head: strike.map { ($0.time, $0.point) }, address: address,
      ballDiameter: ballDiameter, nominal: nominal)
    let setupEnd = min(nominal - 0.6, head.first(where: { $0.takeaway })?.time ?? nominal)
    let asset = AVURLAsset(url: clip.movie)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("The swing video is missing.")
    }
    let turn = try await track.load(.preferredTransform)
    guard turn.a == 0, turn.b == 1, turn.c == -1, turn.d == 0 else {
      throw Issue("Expected an upright swing video.")
    }
    let origin = try await track.load(.timeRange).start.seconds
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    ])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Cannot read the swing video.") }
    reader.add(output)
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: origin + max(0, times[start] - 0.01), preferredTimescale: 60000),
      duration: CMTime(seconds: times[end] - times[start] + 0.04, preferredTimescale: 60000))
    guard reader.startReading() else { throw Issue("Could not start swing analysis.") }
    defer { reader.cancelReading() }
    let body = SwingBodyReader()
    var frames = [Frame]()
    var poseError = false
    var next = 0
    while next < indices.count, let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds - origin
      let expected = times[indices[next]]
      if t < expected - 0.00002 { continue }
      guard abs(t - expected) <= 0.00002, let pixels = CMSampleBufferGetImageBuffer(sample),
        CVPixelBufferGetWidth(pixels) == 1920, CVPixelBufferGetHeight(pixels) == 1080
      else { throw Issue("Video and swing times disagree.") }
      next += 1
      let frame = try autoreleasepool { () throws -> Frame in
        let pose: SwingBody?
        do { pose = try body.detect(pixels, address: address) }
        catch {
          poseError = true
          pose = nil
        }
        // At setup, search by the ball with a grip anchor. Once moving,
        // require a real head observation on this exact frame.
        let observed = head.first { abs($0.time - t) <= 0.00002 }?.point
        let seed = observed ?? (t < setupEnd && pose?.grip != nil ? address : nil)
        var shaft: SwingShaft?
        if let seed, (4...24).contains(ballDiameter) {
          shaft = SwingShaft.detect(
            luma: try ClubTrack.grayscale(pixels, upright: true), head: seed,
            grip: pose?.grip, ballDiameter: ballDiameter)
        }
        var speed: Double?
        // Adjacent 240 fps poses are too noisy for a stable wrist derivative.
        if let prior = frames.last(where: { t - $0.time >= 0.025 }), let p = prior.pose,
          t - prior.time <= 0.055 {
          speed = pose?.handSpeed(since: p, seconds: t - prior.time)
        }
        return Frame(time: expected, pose: pose, shaft: shaft, handSpeed: speed)
      }
      frames.append(frame)
    }
    guard next == indices.count else { throw reader.error ?? Issue("Incomplete swing video.") }
    return Self(
      frames: frames, nominal: nominal, contact: contact,
      reference: reference(in: frames, before: setupEnd), poseError: poseError)
  }
}
