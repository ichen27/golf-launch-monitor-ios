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
    guard let burst = StrikeBurst(ball: setup.ball),
      let frames = try? await burst.frames(url: url, impact: launch.impactSeconds),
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

/// Right-handed Trail view only. The club blocks a direct view of contact.
/// Extrapolate the moving silhouette separately from either side of the ball.
/// The camera and head-shape assumptions make these estimates, in millimetres.
struct TrailContact {
  let lateralMM, heightMM: Double?
  var disagreementMM: SIMD2<Double>?

  var source: String {
    switch (lateralMM, heightMM) {
    case (.some, .some): return "Trail · club track with horizontal and vertical contact estimates."
    case (.some, nil): return "Trail · club track with horizontal contact estimate."
    case (nil, .some): return "Trail · club track with estimated strike height."
    case (nil, nil): return "Trail · pre-impact club track."
    }
  }

  struct Sample {
    let seconds: Double
    let offset: SIMD2<Double>
  }

  // Nominal face axes follow vision/club_pose.py. The shared head depth, arc
  // and ball impulse place the search. Every offset needs image support.
  struct Motion {
    let normal, toe, high, center, velocity, recoil: V3
    let pose: Pose

    init?(
      pose: Pose, launch: Launch, delivery: ClubImpact.Delivery, club: String
    ) {
      guard let head = HorizontalDelivery.headGeometry(club),
        let angles = ClubImpact.orientation(
          head: head.mass, delivery: delivery, elevation: launch.elevation,
          direction: launch.direction, foam: false)
      else { return nil }
      self.pose = pose
      let rad = Double.pi / 180
      func direction(_ bearing: Double, _ elevation: Double) -> V3 {
        let horizontal = pose.forward * cos(bearing * rad) + pose.right * sin(bearing * rad)
        return horizontal * cos(elevation * rad) + pose.up * sin(elevation * rad)
      }
      normal = direction(angles.face, angles.loft)
      toe = direction(angles.face + 90, 0)
      high = direction(angles.face, angles.loft + 90)
      center = pose.center - normal * (radius + head.depth)
      velocity = direction(delivery.path, delivery.attack) * (delivery.speed * 0.44704)
      recoil =
        direction(launch.direction, launch.elevation) * (launch.mph * 0.44704 * 0.04593 / head.mass)
    }

    func position(_ t: Double) -> V3 {
      let delta = velocity * t - recoil * max(0, t)
      let u = simd_dot(delta, pose.forward)
      return center + delta + (pose.up * 0.36 - pose.right * 0.22) * (u * u)
    }

    // Intersect the observed ray with the local parallel plane through the
    // head center. A low clubhead means a high strike. Reject edge-on views.
    func offset(ray: V3, at predicted: V3) -> SIMD2<Double>? {
      let facing = simd_dot(ray, normal)
      guard facing > 0.45 * simd_length(ray) else { return nil }
      let delta = predicted - ray * (simd_dot(predicted, normal) / facing)
      let mm = SIMD2(simd_dot(delta, toe), simd_dot(delta, high)) * 1000
      return abs(mm.x) <= 70 && abs(mm.y) <= 60 ? mm : nil
    }
  }

  static func resolve(_ samples: [Sample]) -> Self? {
    func intercept(_ side: Double) -> SIMD2<Double>? {
      let rows = samples.filter { (0.002...0.0165).contains($0.seconds * side) }
      guard rows.count >= 3, let first = rows.first, let last = rows.last,
        min(abs(first.seconds), abs(last.seconds)) <= 0.0065,
        zip(rows, rows.dropFirst()).allSatisfy({
          (0.003...0.0055).contains($1.seconds - $0.seconds)
        })
      else { return nil }
      let mean = rows.reduce(0) { $0 + $1.seconds } / Double(rows.count)
      let center = rows.reduce(SIMD2<Double>.zero) { $0 + $1.offset } / Double(rows.count)
      var variance = 0.0
      var slope = SIMD2<Double>.zero
      for row in rows {
        let t = row.seconds - mean
        variance += t * t
        slope += (row.offset - center) * t
      }
      slope /= variance
      for row in rows {
        let error = row.offset - center - slope * (row.seconds - mean)
        guard hypot(error.x, error.y) <= 5 else { return nil }
      }
      return center - slope * mean
    }
    guard let before = intercept(-1), let after = intercept(1) else { return nil }
    let mid = (before + after) * 0.5
    // Gate each axis independently. Neither a missing axis nor disagreeing
    // fits are evidence for a centered strike.
    let lateral = abs(before.x - after.x) <= 8 && abs(mid.x) <= 35 ? mid.x : nil
    let height = abs(before.y - after.y) <= 6 && abs(mid.y) <= 18 ? mid.y : nil
    guard lateral != nil || height != nil else { return nil }
    return Self(lateralMM: lateral, heightMM: height,
      disagreementMM: SIMD2(abs(before.x - after.x), abs(before.y - after.y)))
  }

  static func estimate(
    url: URL, setup: Calibration, launch: Launch, club: String, delivery: ClubImpact.Delivery
  ) async -> Self? {
    guard setup.foam == nil, abs(setup.readout) <= 0.005,
      let pose = try? setup.solve(), pose.sensitivity <= 2, (1.4...3.8).contains(pose.range),
      let motion = Motion(pose: pose, launch: launch, delivery: delivery, club: club),
      let burst = StrikeBurst(ball: setup.ball),
      let frames = try? await burst.frames(url: url, impact: launch.impactSeconds),
      !Task.isCancelled
    else { return nil }
    let background = burst.median(frames)
    var samples = [Sample]()
    for frame in frames {
      if Task.isCancelled { return nil }
      var t = frame.seconds
      for _ in 0..<3 {
        let xyz = motion.position(t)
        guard xyz.z > 0.1 else { return nil }
        t = frame.seconds + setup.readout * ((setup.project(xyz).y + 0.5) / 540 - 0.5)
      }
      guard (0.002...0.0165).contains(abs(t)) else { continue }
      let predicted = motion.position(t)
      guard predicted.z > 0.1 else { continue }
      let center = setup.project(predicted)
      let scale = 2 * setup.focal / predicted.z
      guard
        let shift = burst.displacement(
          frame, background: background, setup: setup, center: center, scale: scale,
          requireCompactHead: true)
      else { continue }
      let image = Pixel(center.x + shift.x * scale / 2000, center.y + shift.y * scale / 2000)
      guard let mm = motion.offset(ray: setup.ray(image), at: predicted) else { continue }
      samples.append(Sample(seconds: t, offset: mm))
    }
    return resolve(samples)
  }
}

private struct StrikeBurst {
  let x0, y0: Int
  let width = 940
  let height = 530

  init?(ball: Pixel) {
    guard (0..<960).contains(ball.x), (0..<540).contains(ball.y) else { return nil }
    x0 = min(980, max(0, Int((2 * ball.x + 0.5).rounded(.toNearestOrEven)) - 470))
    y0 = min(550, max(0, Int((2 * ball.y + 0.5).rounded(.toNearestOrEven)) - 330))
  }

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
    guard
      let shift = displacement(
        frame, background: background, setup: setup, center: center, scale: scale,
        requireCompactHead: false)
    else { return nil }
    return .init(seconds: dt, lateralMM: shift.x)
  }

  func displacement(
    _ frame: Frame, background: [UInt8], setup: Calibration, center: Pixel, scale: Double,
    requireCompactHead: Bool
  ) -> SIMD2<Double>? {
    let cx = 2 * center.x + 0.5 - Double(x0)
    let cy = 2 * center.y + 0.5 - Double(y0)
    let margin = 0.096 * scale
    guard cx >= margin, cx + margin < Double(width - 1),
      cy >= margin, cy + margin < Double(height - 1)
    else { return nil }
    var sum = 0.0
    var weighted = SIMD2<Double>.zero
    var active = 0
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
        // Taper the outer 28 mm only. A center-weighted kernel pulls a
        // wood-sized silhouette toward the middle even on off-center shots.
        let prior =
          requireCompactHead
          ? min(1, max(0, (96 - hypot(dx, dy)) / 28))
          : exp(-0.5 * (dx * dx / 2025 + dy * dy / 1024))
        let weight = prior * min(1, (change - 12) / 40)
        sum += weight
        weighted += SIMD2(dx, dy) * weight
        active += 1
      }
    }
    // Reject isolated glints and changes spanning most of the crop (leg,
    // mat movement or shadows). Preserve the archived study threshold.
    if requireCompactHead && (sum < 180 || active > 4700) { return nil }
    return sum >= 80 ? weighted / sum : nil
  }
}
