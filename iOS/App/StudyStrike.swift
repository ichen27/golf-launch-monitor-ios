import AVFoundation
import simd

extension StudySpin {
  // Right-handed silhouette cue from vision.contact_motion. Estimate where
  // the moving head crosses the resting ball from both sides of impact.
  struct Observation {
    let seconds: Double
    let lateralMM: Double
  }

  static func offset(_ observations: [Observation], cosine: Double) -> Double? {
    guard (0.4...1).contains(cosine) else { return nil }
    var sum = 0.0
    for side in [-1.0, 1.0] {
      let points = observations.filter { (0.002...0.0165).contains($0.seconds * side) }
      let t = points.map { $0.seconds * 1000 }
      guard let first = t.min(), let last = t.max(), last - first >= 3,
        min(abs(first), abs(last)) <= 8
      else { return nil }
      let mean = t.reduce(0, +) / Double(t.count)
      let y = points.map(\.lateralMM)
      let center = y.reduce(0, +) / Double(y.count)
      var variance = 0.0
      var covariance = 0.0
      for i in t.indices {
        variance += (t[i] - mean) * (t[i] - mean)
        covariance += (t[i] - mean) * (y[i] - center)
      }
      sum += center - mean * covariance / variance
    }
    let toe = -sum / (2 * cosine)
    return abs(toe) <= 50 ? toe : nil
  }

  static func toeMM(
    url: URL, setup: Calibration, launch: Launch, delivery: ClubImpact.Delivery, club: String
  ) async -> Double? {
    guard available, setup.foam == nil, setup.opticalOnly != true,
      setup.k1 == 0, abs(setup.readout) <= 0.005, reliable(delivery),
      let pose = try? setup.solve(), pose.sensitivity <= 2,
      (1.4...3.8).contains(pose.range), (0..<960).contains(setup.ball.x),
      (0..<540).contains(setup.ball.y), ClubImpact.headMass(club) != nil
    else { return nil }
    let wood = club == "Driver" || club.hasSuffix(" wood")
    let x0 = min(980, max(0, Int((2 * setup.ball.x + 0.5).rounded(.toNearestOrEven)) - 470))
    let y0 = min(550, max(0, Int((2 * setup.ball.y + 0.5).rounded(.toNearestOrEven)) - 330))
    let burst = StrikeBurst(x0: x0, y0: y0)
    guard let frames = try? await burst.frames(url: url, impact: launch.impactSeconds),
      !Task.isCancelled
    else { return nil }
    let background = burst.median(frames)
    var observations = [Observation]()
    for frame in frames {
      guard !Task.isCancelled else { return nil }
      if let point = burst.measure(
        frame, background: background, setup: setup, pose: pose, speed: delivery.speed,
        wood: wood)
      {
        observations.append(point)
      }
    }
    let along = simd_dot(pose.center, pose.forward)
    let across = simd_dot(pose.center, pose.right)
    return offset(observations, cosine: along / hypot(along, across))
  }
}

private struct StrikeBurst {
  let x0, y0: Int
  let width = 940
  let height = 530

  struct Frame {
    let seconds: Double
    let image: [UInt8]
  }

  func frames(url: URL, impact: Double) async throws -> [Frame]? {
    guard impact.isFinite, impact >= 0.024 else { return nil }
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first,
      (230...250).contains(try await track.load(.nominalFrameRate))
    else { return nil }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    guard reader.canAdd(output) else { return nil }
    reader.add(output)
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: impact - 0.025, preferredTimescale: 60000),
      duration: CMTime(seconds: 0.056, preferredTimescale: 60000))
    guard reader.startReading() else { return nil }
    defer { reader.cancelReading() }
    var frames = [Frame]()
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let seconds = CMSampleBufferGetPresentationTimeStamp(sample).seconds - impact
      guard seconds > -0.024, seconds < 0.030 else { continue }
      if let last = frames.last, !(0.0035...0.0049).contains(seconds - last.seconds) {
        return nil
      }
      guard frames.count < 16, let buffer = CMSampleBufferGetImageBuffer(sample),
        let image = crop(buffer)
      else { return nil }
      frames.append(Frame(seconds: seconds, image: image))
    }
    return reader.status == .completed && frames.count >= 9 ? frames : nil
  }

  private func crop(_ buffer: CVPixelBuffer) -> [UInt8]? {
    guard CVPixelBufferGetWidth(buffer) == 1920, CVPixelBufferGetHeight(buffer) == 1080,
      CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let address = CVPixelBufferGetBaseAddress(buffer) else { return nil }
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    var gray = [UInt8](repeating: 0, count: width * height)
    for y in 0..<height {
      let row = address.advanced(by: (y + y0) * stride + x0 * 4)
        .assumingMemoryBound(to: UInt8.self)
      for x in 0..<width {
        let i = x * 4
        let value = 114 * Int(row[i]) + 587 * Int(row[i + 1]) + 299 * Int(row[i + 2])
        gray[y * width + x] = UInt8((value + 500) / 1000)
      }
    }
    return gray
  }

  func median(_ frames: [Frame]) -> [UInt8] {
    var pixels = [UInt8](repeating: 0, count: width * height)
    var values = [UInt8](repeating: 0, count: frames.count)
    let mid = frames.count / 2
    for i in pixels.indices {
      for j in frames.indices { values[j] = frames[j].image[i] }
      values.sort()
      pixels[i] = UInt8((Int(values[mid]) + Int(values[(frames.count - 1) / 2])) / 2)
    }
    return pixels
  }

  private func sample(_ pixels: [UInt8], _ x: Double, _ y: Double) -> Double {
    let i = Int(y) * width + Int(x)
    let u = x - floor(x)
    let v = y - floor(y)
    let a = Double(pixels[i]) * (1 - u) + Double(pixels[i + 1]) * u
    let b = Double(pixels[i + width]) * (1 - u) + Double(pixels[i + width + 1]) * u
    return a * (1 - v) + b * v
  }

  func measure(
    _ frame: Frame, background: [UInt8], setup: Calibration, pose: Pose,
    speed: Double, wood: Bool
  ) -> StudySpin.Observation? {
    // Reproject the search center to the row's exposure time. The swing
    // arc places the crop only. The displacement comes from pixel changes.
    var dt = frame.seconds
    var center = Pixel(0, 0)
    var scale = 0.0
    for _ in 0..<3 {
      let u = dt * speed * 0.44704 * (dt < 0 ? 1 : 0.73)
      var xyz = pose.center + pose.forward * (u - (wood ? 0.062 : 0.032))
      xyz += pose.right * (-0.22 * u * u - 0.03 * u)
      xyz += pose.up * (0.34 * u * u + (wood ? 0.02 : -0.035) * u)
      guard xyz.z > 0.1 else { return nil }
      center = setup.project(xyz)
      scale = 2 * setup.focal / xyz.z
      dt = frame.seconds + setup.readout * ((center.y + 0.5) / 540 - 0.5)
    }
    guard (0.002...0.0165).contains(abs(dt)) else { return nil }
    let cx = 2 * center.x + 0.5 - Double(x0)
    let cy = 2 * center.y + 0.5 - Double(y0)
    let margin = 0.096 * scale
    guard cx >= margin, cx + margin < Double(width - 1),
      cy >= margin, cy + margin < Double(height - 1)
    else { return nil }
    var sum = 0.0
    var weighted = 0.0
    for j in -48...48 {
      let dy = Double(j) * 2
      let y = cy + dy * scale / 1000
      for i in -48...48 {
        let dx = Double(i) * 2
        let x = cx + dx * scale / 1000
        if hypot(
          x + Double(x0) - 2 * setup.ball.x - 0.5,
          y + Double(y0) - 2 * setup.ball.y - 0.5) <= 0.025 * scale
        {
          continue
        }
        let change = abs(sample(frame.image, x, y) - sample(background, x, y))
        if change <= 12 { continue }
        let prior = exp(-0.5 * (dx * dx / 2025 + dy * dy / 1024))
        let weight = prior * min(1, (change - 12) / 40)
        sum += weight
        weighted += weight * dx
      }
    }
    return sum >= 80 ? .init(seconds: dt, lateralMM: weighted / sum) : nil
  }
}
