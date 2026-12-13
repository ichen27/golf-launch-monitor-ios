import AVFoundation
import VideoToolbox
import simd

// A departure is a recording trigger only. BallNet and the launch fit still
// have to find an actual outgoing track before the virtual ball can move.
struct SwingTrigger {
  enum Event { case waiting, armed, impact, complete }
  private var restSince: Double?
  private var last: Double?
  private var baseline = SIMD3<Double>.zero
  private var absent = 0
  private(set) var armed = false
  private(set) var departure: Double?

  mutating func observe(_ level: SIMD3<Double>, at time: Double, verified: Bool) -> Event {
    if let departure { return time - departure >= 0.22 ? .complete : .impact }
    if let last, time <= last || time - last > 0.04 { self = Self() }
    last = time
    if !armed {
      guard verified, level.max() >= 82 else {
        restSince = nil
        return .waiting
      }
      if restSince == nil || simd_abs(baseline - level).max() > 28 {
        restSince = time
        baseline = level
      }
      armed = time - (restSince ?? time) >= 0.25
      return armed ? .armed : .waiting
    }
    // A colored ball can reveal a lighter mat, or one of equal brightness.
    // The changing tee color only starts analysis. A moving track is required.
    if simd_abs(level - baseline).max() >= 35 {
      absent += 1
      if absent >= 3 {
        departure = time
        return .impact
      }
    } else {
      absent = 0
      baseline += (level - baseline) * 0.04
      if !verified {
        self = Self()
        return .waiting
      }
    }
    return .armed
  }

  static func teeColor(_ image: CVPixelBuffer, at point: Pixel) -> SIMD3<Double>? {
    guard CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let p = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) else {
      return nil
    }
    let w = CVPixelBufferGetWidth(image)
    let h = CVPixelBufferGetHeight(image)
    let stride = CVPixelBufferGetBytesPerRow(image)
    let x = Int((point.x + 0.5) * Double(w) / 960)
    let y = Int((point.y + 0.5) * Double(h) / 540)
    let r = max(2, w / 320)
    guard x >= r, y >= r, x + r <= w, y + r <= h else { return nil }
    var sum = SIMD3<Double>.zero
    for row in y - r..<y + r {
      for col in x - r..<x + r {
        let i = row * stride + 4 * col
        sum += SIMD3(Double(p[i + 2]), Double(p[i + 1]), Double(p[i]))
      }
    }
    return sum / Double(4 * r * r)
  }
}

// Store a short compressed history, never the capture device's raw buffers.
// GOP-aligned trimming keeps the first frame independently decodable.
final class ImpactBuffer {
  private let encoder: VTCompressionSession
  private let fps: Int
  private let lock = NSLock()
  private var frames: [CMSampleBuffer] = []
  private var failure = false
  init(format: CaptureInfo) throws {
    var session: VTCompressionSession?
    fps = format.fps
    guard
      VTCompressionSessionCreate(
        allocator: nil, width: Int32(format.width),
        height: Int32(format.height), codecType: kCMVideoCodecType_H264,
        encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil,
        outputCallback: nil, refcon: nil, compressionSessionOut: &session) == noErr,
      let session
    else { throw Issue("High speed video encoder unavailable.") }
    encoder = session
    let settings: [CFString: Any] = [
      kVTCompressionPropertyKey_RealTime: true,
      kVTCompressionPropertyKey_AllowFrameReordering: false,
      kVTCompressionPropertyKey_MaxKeyFrameInterval: max(1, fps / 4),
      kVTCompressionPropertyKey_ExpectedFrameRate: fps,
      kVTCompressionPropertyKey_AverageBitRate: fps * 300000,
    ]
    guard VTSessionSetProperties(session, propertyDictionary: settings as CFDictionary) == noErr
    else {
      throw Issue("Unable to configure high speed recording.")
    }
  }
  deinit { VTCompressionSessionInvalidate(encoder) }

  func append(_ image: CVPixelBuffer, time: CMTime) throws {
    let status = VTCompressionSessionEncodeFrame(
      encoder, imageBuffer: image,
      presentationTimeStamp: time, duration: CMTime(value: 1, timescale: Int32(fps)),
      frameProperties: nil, infoFlagsOut: nil
    ) { [weak self] status, flags, sample in
      guard let self else { return }
      self.lock.lock()
      defer { self.lock.unlock() }
      guard status == noErr else {
        self.failure = true
        return
      }
      guard let sample, !flags.contains(.frameDropped) else { return }
      self.frames.append(sample)
      if self.frames.count > self.fps * 2 {
        let cut = self.frames.indices.dropFirst().first { i in
          let attrs =
            CMSampleBufferGetSampleAttachmentsArray(self.frames[i], createIfNecessary: false)
            as? [[String: Any]]
          return attrs?.first?[kCMSampleAttachmentKey_NotSync as String] as? Bool != true
        }
        if let cut {
          self.frames.removeFirst(cut)
        } else {
          self.frames.removeAll()
          self.failure = true
        }
      }
    }
    guard status == noErr, !lock.withLock({ failure }) else {
      throw Issue("Impact recording failed.")
    }
  }
  func drain() throws -> [CMSampleBuffer] {
    guard
      VTCompressionSessionCompleteFrames(encoder, untilPresentationTimeStamp: .invalid) == noErr,
      !lock.withLock({ failure }), frames.count >= 5
    else { throw Issue("Too few frames to track the ball.") }
    return frames
  }
  static func write(_ frames: [CMSampleBuffer], to url: URL) async throws {
    guard let first = frames.first, let description = first.formatDescription else {
      throw Issue("No video frames.")
    }
    let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
    let input = AVAssetWriterInput(
      mediaType: .video, outputSettings: nil, sourceFormatHint: description)
    input.mediaTimeScale = 60000
    guard writer.canAdd(input) else { throw Issue("Cannot save the impact video.") }
    writer.add(input)
    guard writer.startWriting() else { throw writer.error ?? Issue("Cannot start recording.") }
    defer { if writer.status == .writing { writer.cancelWriting() } }
    writer.startSession(atSourceTime: first.presentationTimeStamp)
    for frame in frames {
      let deadline = ContinuousClock.now + .seconds(5)
      while !input.isReadyForMoreMediaData && writer.status == .writing {
        guard ContinuousClock.now < deadline else { throw Issue("Video export stalled.") }
        try await Task.sleep(for: .milliseconds(3))
      }
      guard input.append(frame) else { throw writer.error ?? Issue("Video export failed.") }
    }
    input.markAsFinished()
    await writer.finishWriting()
    guard writer.status == .completed else { throw writer.error ?? Issue("Recording interrupted.") }
  }
}

/// State confined to the capture queue. Never change the sampling point while
/// armed, including during club occlusion and the post-impact recording window.
struct PlacementTracker {
  let zone: PlacementZone
  let setup: Calibration
  private var alignment = BallAlignment()
  private var verifiedAt = -Double.infinity
  private(set) var placement: Calibration?
  private var gate = SwingTrigger()
  init(zone: PlacementZone, setup: Calibration) {
    self.zone = zone
    self.setup = setup
  }

  mutating func scan(_ points: [Pixel], at time: Double) {
    if gate.armed, let placement {
      if BallAlignment.verified(points.filter(zone.contains), at: placement.ball) {
        verifiedAt = time
      }
      return
    }
    guard let point = alignment.update(points, in: zone), let adjusted = setup.placed(at: point)
    else {
      gate = SwingTrigger()
      placement = nil
      return
    }
    if (placement?.ball.distance(point) ?? .infinity) > 3 {
      gate = SwingTrigger()
      placement = adjusted
    }
    verifiedAt = time
  }

  mutating func observe(_ image: CVPixelBuffer, at time: Double) -> SwingTrigger.Event {
    guard let placement, let color = SwingTrigger.teeColor(image, at: placement.ball) else {
      return .waiting
    }
    let event = gate.observe(color, at: time, verified: time - verifiedAt < 0.55)
    if event == .waiting && time - verifiedAt >= 0.55 {
      self.placement = nil
      alignment = BallAlignment()
    }
    return event
  }
}
