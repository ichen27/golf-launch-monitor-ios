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
  private var motion = DepartureEvidence()
  private var absent = 0
  private var returned = 0
  private var holdingRim = false
  private var clearCenters = 0
  private(set) var armed = false
  private(set) var departure: Double?

  // The club can cover the center for much longer than three frames at
  // address. Look for the resting ball's color around the covered patch.
  mutating func observe(
    _ image: CVPixelBuffer, at point: Pixel, time: Double, verified: Bool, allowArm: Bool = true
  ) -> Event {
    guard let level = Self.teeColor(image, at: point) else { return .waiting }
    // A moving white ball can still overlap the tee for the first few
    // frames. Only a persistent cap can veto an already tentative pass.
    let checkWhite = holdingRim || departure.map { time - $0 >= 0.040 } == true
    let covered = armed && simd_abs(level - baseline).max() >= 35
      && visibleRim(image, at: point, checkWhite: checkWhite)
    let event = observe(level, at: time, verified: verified, covered: covered, allowArm: allowArm)
    holdingRim = covered && event == .armed
    guard armed else { return event }
    // The club's shadow can be present when the initial center is
    // learned. Recover its brighter, unobscured color only after three
    // consistent neutral centers inside the verified white rim.
    if holdingRim && verified && baseline.min() >= 145 && level.min() >= max(180, baseline.min())
      && level.max() - level.min() <= 40
    {
      clearCenters += 1
      if clearCenters >= 3 {
        baseline = level
        holdingRim = false
        clearCenters = 0
      }
    } else {
      clearCenters = 0
    }
    if holdingRim {
      // Do not learn the club as background or carry its motion forward.
      motion.clearPass()
    } else if departure == nil && absent == 0 {
      motion.rest(image, at: point, time: time)
    } else {
      motion.check(image, at: point, color: baseline, time: time)
    }
    guard let departure else { return event }
    if let first = motion.outgoingAt {
      // A slow club can hide the ball well before impact. Keep the video
      // tail relative to the first outward motion, not the first dark frame.
      if first - departure > 0.020 {
        self.departure = first
        return .impact
      }
      return event
    }
    let elapsed = time - departure
    if (elapsed >= 0.10 && motion.wideObstruction) || (elapsed >= 0.35 && motion.obstructed) {
      // A walk-through must earn a fresh lock. Give a localized cover
      // more time to clear, even when a colored ball is completely hidden.
      self = Self()
      return .waiting
    }
    // Wait for a return only when a cover is plausible. Preserve the
    // usual 220 ms window on a clear, low-contrast departure.
    return motion.obstructed ? .impact : event
  }

  private func visibleRim(_ image: CVPixelBuffer, at point: Pixel, checkWhite: Bool) -> Bool {
    let spread = baseline.max() - baseline.min()
    let colored = spread >= max(58, baseline.max() * 0.4)
    let white = checkWhite && spread <= 55 && baseline.min() >= 145
    guard colored || white,
      CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess
    else { return false }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let p = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) else {
      return false
    }
    let w = CVPixelBufferGetWidth(image)
    let h = CVPixelBufferGetHeight(image)
    let stride = CVPixelBufferGetBytesPerRow(image)
    let hue = (baseline - baseline.min()) / max(spread, 1)
    var matches = 0
    for dy in -4...4 {
      for dx in -4...4 {
        let x = Int((point.x + 0.5 + Double(dx) * 2) * Double(w) / 960)
        let y = Int((point.y + 0.5 + Double(dy) * 2) * Double(h) / 540)
        guard x >= 0, x < w, y >= 0, y < h else { continue }
        let i = y * stride + x * 4
        let rgb = SIMD3(Double(p[i + 2]), Double(p[i + 1]), Double(p[i]))
        let chroma = rgb.max() - rgb.min()
        if white {
          // Check the rim against its surroundings. A uniformly bright mat
          // must not stand in for the original white ball.
          guard (2...9).contains(dx * dx + dy * dy), chroma <= 48,
            rgb.min() >= max(170, baseline.min() - 25), simd_abs(rgb - baseline).max() <= 45
          else { continue }
          let u = Int((point.x + 0.5 + Double(dx) * 6) * Double(w) / 960)
          let v = Int((point.y + 0.5 + Double(dy) * 6) * Double(h) / 540)
          guard u >= 0, u < w, v >= 0, v < h else { continue }
          let k = v * stride + u * 4
          let outside = min(p[k], p[k + 1], p[k + 2])
          if rgb.min() - Double(outside) >= 24 {
            matches += 1
            if matches >= 4 { return true }
          }
        } else if chroma >= max(55, spread * 0.45),
          simd_abs((rgb - rgb.min()) / chroma - hue).max() < 0.19
        {
          matches += 1
          if matches >= 8 { return true }
        }
      }
    }
    return false
  }

  mutating func observe(
    _ level: SIMD3<Double>, at time: Double, verified: Bool, covered: Bool = false,
    allowArm: Bool = true
  ) -> Event {
    let changed = simd_abs(level - baseline).max() >= 35 && !covered
    if let departure {
      // A full occlusion can also hide the rim. Cancel a tentative capture
      // when the ball reappears and continue watching the same placement.
      returned = changed ? 0 : returned + 1
      if returned >= 3 {
        self.departure = nil
        absent = 0
        returned = 0
        last = time
        return .armed
      }
      return time - departure >= 0.22 && returned == 0 ? .complete : .impact
    }
    // A brief frame stall must not erase a verified placement just as the ball leaves.
    // Still require consecutive observations when first establishing the lock.
    if let last, time <= last || time - last > (armed ? 0.10 : 0.04) { self = Self() }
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
      armed = allowArm && time - (restSince ?? time) >= 0.16
      return armed ? .armed : .waiting
    }
    // A colored ball can reveal a lighter mat, or one of equal brightness.
    // The changing tee color only starts analysis. A moving track is required.
    if changed {
      absent += 1
      if absent >= 3 {
        departure = time
        return .impact
      }
    } else {
      absent = 0
      if !covered { baseline += (level - baseline) * 0.04 }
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

// A covered tee and a departing ball both change the center patch. Compare a
// sparse patch with the last clear view, looking for newly visible ball-colored
// pixels moving away from the tee. Never retain camera-owned pixel buffers.
private struct DepartureEvidence {
  private var background = [SIMD3<UInt8>]()
  private var sampled = -Double.infinity
  private var nearest = Int.max
  private var nearestTime = -Double.infinity
  private(set) var outgoingAt: Double?
  private var blockedFrames = 0
  private var wideFrames = 0
  private var checked = 0
  private var distinctive = false

  var wideObstruction: Bool { wideFrames >= 4 }
  var obstructed: Bool { checked >= 5 && (distinctive || blockedFrames >= 4) }

  mutating func clearPass() {
    nearest = .max
    nearestTime = -.infinity
    outgoingAt = nil
    blockedFrames = 0
    wideFrames = 0
    checked = 0
  }

  mutating func rest(_ image: CVPixelBuffer, at point: Pixel, time: Double) {
    clearPass()
    guard time - sampled >= 0.08 else { return }
    sampled = time
    background = Self.grid(image, at: point)
  }

  private static let columns = 81
  private static func grid(_ image: CVPixelBuffer, at point: Pixel) -> [SIMD3<UInt8>] {
    guard CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess else { return [] }
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    guard let p = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) else {
      return []
    }
    let w = CVPixelBufferGetWidth(image)
    let h = CVPixelBufferGetHeight(image)
    let row = CVPixelBufferGetBytesPerRow(image)
    var grid = [SIMD3<UInt8>]()
    grid.reserveCapacity(columns * 60)
    for j in 0..<60 {
      let y = Int((point.y + 0.5 + Double(24 - 3 * j)) * Double(h) / 540)
      for i in 0..<columns {
        let x = Int((point.x + 0.5 + Double(3 * i - 120)) * Double(w) / 960)
        guard x >= 0, x < w, y >= 0, y < h else {
          grid.append(.zero)
          continue
        }
        let k = y * row + 4 * x
        grid.append(SIMD3(p[k + 2], p[k + 1], p[k]))
      }
    }
    return grid
  }

  mutating func check(_ image: CVPixelBuffer, at point: Pixel, color: V3, time: Double) {
    guard outgoingAt == nil, !background.isEmpty else { return }
    let grid = Self.grid(image, at: point)
    guard grid.count == background.count else { return }
    checked += 1
    let spread = color.max() - color.min()
    distinctive = spread >= max(58, color.max() * 0.4)
    let hue = (color - color.min()) / max(1, spread)
    var changed = 0
    var hits = 0
    var xSum = 0
    var ySum = 0
    for k in grid.indices {
      let rgb = V3(grid[k])
      guard simd_abs(rgb - V3(background[k])).max() >= 35 else { continue }
      let x = 3 * (k % Self.columns) - 120
      let y = 3 * (k / Self.columns) - 24
      if abs(x) <= 36 && abs(y) <= 24 && x * x + y * y >= 144 { changed += 1 }
      guard y >= 6, x * x + y * y >= 144 else { continue }
      let sat = rgb.max() - rgb.min()
      if distinctive {
        guard sat >= max(40, spread * 0.32),
          simd_abs((rgb - rgb.min()) / sat - hue).max() < 0.24
        else { continue }
      } else if rgb.min() < max(100, color.min() * 0.65) || sat > 55 {
        continue
      }
      hits += 1
      xSum += x
      ySum += y
    }
    if changed >= 65 { blockedFrames += 1 }
    // More than half the surrounding patch changed, well beyond the
    // ball itself. A persistent foreground object is not outward motion.
    if changed >= 190 { wideFrames += 1 }
    guard !wideObstruction, ((distinctive ? 2 : 3)...85).contains(hits) else { return }
    let distance = Int(hypot(Double(xSum), Double(ySum)) / Double(hits))
    // Never link an old glint on the incoming club to a later departure.
    if time - nearestTime > 0.025 { nearest = .max }
    if nearest < distance - 3 {
      outgoingAt = nearestTime
    } else if distinctive && checked <= 3 && distance > 70 && hits >= 4 {
      // A fast drive can clear the patch before a second sample.
      outgoingAt = time
    } else if distance < nearest {
      nearest = distance
      nearestTime = time
    }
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
  private var dropped = 0
  var droppedFrames: Int { lock.withLock { dropped } }
  static func keyframe(_ sample: CMSampleBuffer) -> Bool {
    let attrs =
      CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false)
      as? [[String: Any]]
    return attrs?.first?[kCMSampleAttachmentKey_NotSync as String] as? Bool != true
  }
  convenience init(format: CaptureInfo) throws {
    try self.init(width: format.width, height: format.height, fps: format.fps)
  }

  init(width: Int, height: Int, fps: Int) throws {
    var session: VTCompressionSession?
    self.fps = fps
    guard
      VTCompressionSessionCreate(
        allocator: nil, width: Int32(width),
        height: Int32(height), codecType: kCMVideoCodecType_H264,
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
      guard let sample, !flags.contains(.frameDropped) else {
        self.dropped += 1
        return
      }
      self.frames.append(sample)
      if self.frames.count > self.fps * 6
        || time.seconds - self.frames[0].presentationTimeStamp.seconds > 6
      {
        let cut = self.frames.indices.dropFirst().first { Self.keyframe(self.frames[$0]) }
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
  // A backup signal may arrive late. Trim by presentation time so the
  // existing end-relative launch analyzer sees the same post-impact tail.
  func drain(endingAt target: Double? = nil, fullHistory: Bool = false) throws -> [CMSampleBuffer] {
    guard
      VTCompressionSessionCompleteFrames(encoder, untilPresentationTimeStamp: .invalid) == noErr,
      let snapshot = lock.withLock({ failure ? nil : frames }), snapshot.count >= 5
    else { throw Issue("Too few frames to track the ball.") }
    if fullHistory { return snapshot }
    return try window(snapshot, endingAt: target ?? snapshot.last!.presentationTimeStamp.seconds)
  }

  // A rolling capture must never flush or stall the encoder while waiting for
  // follow-through. Retain compressed packets only when the tail is ready.
  func history(through end: Double) -> [CMSampleBuffer]? {
    lock.withLock {
      guard let last = frames.last, last.presentationTimeStamp.seconds >= end else { return nil }
      return frames
    }
  }

  // Diagnostics can only copy packets the encoder has already finished.
  func evidence(around time: Double) -> [CMSampleBuffer]? {
    let snapshot = lock.withLock { frames }
    guard let last = snapshot.last, last.presentationTimeStamp.seconds >= time else { return nil }
    let end = min(time + 0.45, last.presentationTimeStamp.seconds)
    guard let clip = try? window(snapshot, endingAt: end),
      let first = clip.first, first.presentationTimeStamp.seconds <= time else { return nil }
    return clip
  }

  private func window(_ snapshot: [CMSampleBuffer], endingAt end: Double) throws -> [CMSampleBuffer] {
    guard
      let stop = snapshot.lastIndex(where: { $0.presentationTimeStamp.seconds <= end + 0.0001 }),
      let start = snapshot.indices.first(where: {
        $0 <= stop && stop - $0 < fps * 2 && end - snapshot[$0].presentationTimeStamp.seconds <= 2
          && Self.keyframe(snapshot[$0])
      }), stop - start >= 4
    else { throw Issue("Impact window unavailable.") }
    return Array(snapshot[start...stop])
  }
  static func write(
    _ frames: [CMSampleBuffer], to url: URL, mount: FullSwingMount = .landscape
  ) async throws {
    guard let first = frames.first, let description = first.formatDescription else {
      throw Issue("No video frames.")
    }
    let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
    let input = AVAssetWriterInput(
      mediaType: .video, outputSettings: nil, sourceFormatHint: description)
    input.mediaTimeScale = 60000
    if mount == .portrait {
      let height = Int(CMVideoFormatDescriptionGetDimensions(description).height)
      input.transform = mount.transform(height: height)
    }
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
  private(set) var verifiedAt = -Double.infinity
  private(set) var placement: Calibration?
  private var gate = SwingTrigger()
  private enum Warmup { case tentative, confirmed, missedScan }
  private var warmup = Warmup.tentative
  var departure: Double? { gate.departure }
  init(zone: PlacementZone, setup: Calibration) {
    self.zone = zone.projected(in: setup)
    self.setup = setup
  }

  mutating func scan(_ points: [Pixel], at time: Double) {
    if gate.armed, let placement {
      if BallAlignment.verified(points.filter(zone.contains), at: placement.ball) {
        verifiedAt = time
      }
      return
    }
    // After three consistent sightings, one blank scan can land just short of
    // 160 ms of rest. Keep sampling color but require a new match to arm.
    if warmup == .confirmed, !points.contains(where: zone.contains),
      time - verifiedAt < BallAlignment.freshness
    {
      warmup = .missedScan
      return
    }
    warmup = .tentative
    guard let point = alignment.update(points, in: zone), let adjusted = setup.placed(at: point)
    else {
      gate = SwingTrigger()
      placement = nil
      return
    }
    if (placement?.ball.distance(point) ?? .infinity) > 3 {
      gate = SwingTrigger()
      placement = adjusted
    } else {
      warmup = .confirmed
    }
    verifiedAt = time
  }

  mutating func observe(_ image: CVPixelBuffer, at time: Double) -> SwingTrigger.Event {
    guard let placement else {
      return .waiting
    }
    let wasArmed = gate.armed
    let event = gate.observe(
      image, at: placement.ball, time: time, verified: time - verifiedAt < BallAlignment.freshness,
      allowArm: warmup != .missedScan)
    if event == .waiting && (time - verifiedAt >= BallAlignment.freshness || wasArmed) {
      self.placement = nil
      warmup = .tentative
      alignment = BallAlignment()
    }
    return event
  }
}
