import Accelerate
import AVFoundation
import simd

/// One reader per attempt. Decode at source timing, keep a small luma window,
/// and sample body pose more often where the club passes the ball.
final class SwingFrames {
  let body = GolferTracker()
  private(set) var sampled = 0
  private var previous = -Double.infinity
  private(set) var patches: [(time: Double, luma: [UInt8])] = []

  static func due(_ time: Double, last: Double) -> Bool {
    let gap = abs(time) <= 0.070 ? 0.0075 : 0.061
    return (-0.85...0.48).contains(time) && time - last >= gap
  }

  private func take(_ pixel: CVPixelBuffer, time: Double, portrait: Bool, space: SwingSpace) {
    let sampleBody = sampled < 48 && Self.due(time, last: previous)
    if sampleBody {
      sampled += 1
      previous = time
      body.observe(pixel, time: time, portrait: portrait, space: space)
    }
    // Preserve every observed frame in the launch interval, even when Vision
    // runs at a lower rate. Never interpolate a ball center for a missing image.
    guard (sampleBody || (portrait && (-0.016...0.066).contains(time))),
      abs(time) <= 0.071, patches.count < 32, CVPixelBufferGetPlaneCount(pixel) == 2,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddressOfPlane(pixel, 0) else { return }
    var source = vImage_Buffer(data: base,
      height: vImagePixelCount(CVPixelBufferGetHeightOfPlane(pixel, 0)),
      width: vImagePixelCount(CVPixelBufferGetWidthOfPlane(pixel, 0)),
      rowBytes: CVPixelBufferGetBytesPerRowOfPlane(pixel, 0))
    var image = [UInt8](repeating: 0, count: 960 * 540)
    let code = image.withUnsafeMutableBytes { bytes -> vImage_Error in
      var target = vImage_Buffer(data: bytes.baseAddress, height: 540, width: 960, rowBytes: 960)
      return vImageScale_Planar8(&source, &target, nil, vImage_Flags(kvImageNoFlags))
    }
    if code == kvImageNoError { patches.append((time, image)) }
  }

  func movie(_ url: URL, portrait: Bool, event: Double, space: SwingSpace) async throws {
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first,
      try await track.load(.naturalSize) == CGSize(width: 1920, height: 1080)
    else { throw Issue("The saved Main view no longer matches the setup.") }
    let start = try await track.load(.timeRange).start.seconds
    // Portrait clock is relative to the first sample. Trail stores raw PTS.
    let zero = portrait ? start + event : event
    guard zero.isFinite, zero >= start - 0.03 else { throw Issue("Missing video timing.") }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    ])
    output.alwaysCopiesSampleData = false
    let from = max(start, zero - 0.86)
    reader.timeRange = CMTimeRange(start: CMTime(seconds: from, preferredTimescale: 60000),
      duration: CMTime(seconds: zero + 0.49 - from, preferredTimescale: 60000))
    guard reader.canAdd(output) else { throw Issue("Cannot inspect this recording.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Cannot open the swing movie.") }
    defer { if reader.status == .reading { reader.cancelReading() } }
    var last = -Double.infinity
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let time = sample.presentationTimeStamp.seconds - zero
      guard time.isFinite, time > last, let pixel = sample.imageBuffer else {
        throw Issue("Inconsistent swing timestamps.")
      }
      last = time
      autoreleasepool { take(pixel, time: time, portrait: portrait, space: space) }
    }
    guard reader.status == .completed, sampled > 0 else {
      throw reader.error ?? Issue("Missing frames around the swing.")
    }
  }

  /// Saved impact bursts contain the native luma grid with no chroma. Neutral
  /// chroma allows the same Vision reader to handle this short field of view.
  static func buffer(_ data: Data, index: Int) -> CVPixelBuffer? {
    let n = 960 * 540
    guard index >= 0, index < data.count / n else { return nil }
    var pixel: CVPixelBuffer?
    guard CVPixelBufferCreate(nil, 960, 540, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
      nil, &pixel) == kCVReturnSuccess, let pixel,
      CVPixelBufferLockBaseAddress(pixel, []) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, []) }
    guard let y = CVPixelBufferGetBaseAddressOfPlane(pixel, 0),
      let uv = CVPixelBufferGetBaseAddressOfPlane(pixel, 1) else { return nil }
    let stride = CVPixelBufferGetBytesPerRowOfPlane(pixel, 0)
    data.withUnsafeBytes { bytes in
      guard let p = bytes.baseAddress else { return }
      for row in 0..<540 { memcpy(y + row * stride, p + index * n + row * 960, 960) }
    }
    memset(uv, 128, CVPixelBufferGetBytesPerRowOfPlane(pixel, 1) * 270)
    return pixel
  }

  func impact(_ data: Data, times: [Double], event: Double, space: SwingSpace) throws {
    for (index, timestamp) in times.enumerated() {
      try Task.checkCancellation()
      let time = timestamp - event
      if Self.due(time, last: previous) {
        try autoreleasepool {
          guard let pixel = Self.buffer(data, index: index) else { throw Issue("Incomplete impact image.") }
          take(pixel, time: time, portrait: false, space: space)
        }
      }
    }
  }

  func supplement(_ original: [SwingObservation], poses: [GolferFrame], space: SwingSpace,
    readout: Double) -> [SwingObservation] {
    var heads = original
    for sample in patches {
      guard !Task.isCancelled,
        !original.contains(where: { abs($0.time - sample.time) < 0.0022 }),
        let grip = poses.first(where: { abs($0.time - sample.time) < 0.00001 })?.grip,
        let other = patches.first(where: { (0.012...0.025).contains(abs($0.time - sample.time)) }),
        let hit = ClubTrack3D.detect(luma: sample.luma, reference: other.luma,
          time: sample.time, grip: grip, space: space),
        let point = SwingInputs.point(hit.pixel, at: sample.time, event: 0, readout: readout,
          confidence: hit.confidence),
        !heads.contains(where: { abs($0.time - point.time) < 0.002 }) else { continue }
      heads.append(point)
    }
    return heads.sorted { $0.time < $1.time }
  }
}
