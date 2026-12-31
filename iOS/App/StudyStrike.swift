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
  var ironEvidence: IronEvidence?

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

  // Face axes follow lead::spin_evidence::contrast::pose. The shared head depth, arc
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
    let original = resolve(samples)
    guard club == "7 iron", setup.k1 == 0, setup.opticalOnly != true,
      (0...3).contains(launch.medianPixelError), StudySpin.reliable(delivery),
      !Task.isCancelled else { return original }
    let points = frames.compactMap {
      burst.highlight($0, background: background, setup: setup, pose: pose)
    }
    var contact = original ?? Self(lateralMM: nil, heightMM: nil)
    let seed = contourSeed(samples, original: contact)
    var evidence = contours(burst: burst, frames: frames, background: background,
      setup: setup, motion: motion, prior: seed, samples: samples)
    evidence.speed = speed(points, setup: setup, pose: pose, delivery: delivery)
    if evidence == IronEvidence() || Task.isCancelled { return original }
    contact.ironEvidence = evidence
    return contact
  }
}

struct StrikeBurst {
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

// Additional seven-iron evidence for the shared model. The conventional
// silhouette estimate and its two-sided disagreement remain untouched.
extension TrailContact {
  struct IronEvidence: Codable, Equatable {
    var speed, lateralMM, heightMM: Double?
  }

  struct Highlight {
    let seconds: Double
    let point: SIMD2<Double>  // Native 1920 × 1080 pixels.
    let paired: Bool
  }

  // Regularized least squares with one independent unit-normal prior per
  // scaled parameter. Solve the positive definite normal equations and
  // propagate the first parameter's sensitivity to observation noise.
  private struct Fit {
    var matrix: [[Double]]

    init(_ n: Int) {
      matrix = Array(repeating: Array(repeating: 0, count: n + 2), count: n)
      for i in 0..<n { matrix[i][i] = 1 }
      matrix[0][n + 1] = 1
    }

    mutating func add(_ j: [Double], residual: Double, weight: Double) {
      for i in j.indices {
        for k in j.indices { matrix[i][k] += j[i] * j[k] * weight }
        matrix[i][j.count] += j[i] * residual * weight
      }
    }

    mutating func solve() -> (value: [Double], sensitivity: Double)? {
      let n = matrix.count
      for i in 0..<n {
        let pivot = matrix[i][i]
        guard pivot.isFinite, pivot > 0 else { return nil }
        for j in i..<(n + 2) { matrix[i][j] /= pivot }
        let row = matrix[i]
        for k in 0..<n where k != i {
          let a = matrix[k][i]
          for j in i..<(n + 2) { matrix[k][j] -= a * row[j] }
        }
      }
      let values = matrix.map { $0[n] }
      guard values.allSatisfy(\.isFinite) else { return nil }
      return (values, sqrt(matrix[0][n + 1]))
    }
  }

  // Inclined circular arc of the moving lip, as in lead::spin_evidence::contrast::iron.
  // Speed, path, attack, radius, plane inclination, transverse and vertical
  // offset vary together. Short tracks otherwise confuse depth with speed.
  static func lip(_ p: [Double], at t: Double, pose: Pose) -> V3 {
    let rad = Double.pi / 180
    let path = p[1] * rad, attack = p[2] * rad, tilt = p[4] * rad
    let level = pose.forward * cos(path) + pose.right * sin(path)
    let tangent = level * cos(attack) + pose.up * sin(attack)
    let normal = pose.up * sin(tilt) - pose.right * cos(tilt)
    let inward = simd_normalize(normal - tangent * simd_dot(normal, tangent))
    let a = t * p[0] * 0.44704 / p[3]
    let origin = pose.center - pose.forward * 0.036
    let shift = (pose.right * p[5] + pose.up * p[6]) / 1000
    return origin + shift + (tangent * sin(a) + inward * (1 - cos(a))) * p[3]
  }

  static func speed(
    _ points: [Highlight], setup: Calibration, pose: Pose, delivery: ClubImpact.Delivery
  ) -> Double? {
    guard let start = points.first, let end = points.last,
      points.count >= 4, points.filter(\.paired).count >= 2,
      start.seconds >= -0.023, (-0.006 ... -0.0004).contains(end.seconds),
      end.seconds - start.seconds >= 0.011,
      zip(points, points.dropFirst()).allSatisfy({ $1.seconds - $0.seconds >= 0.003 }),
      (20...130).contains(delivery.speed), (0...10).contains(delivery.speedError)
    else { return nil }
    let seed = [80.0, 0, -3, 1.5, 57, 0, 0]
    let scales = [100.0, 4, 3, 0.20, 6, 10, 8]
    let ranges = [20.0...130, -20...20, -15...15, 0.8...3, 25...89, -60...60, -30...35]
    func project(_ p: [Double], _ t: Double) -> SIMD2<Double>? {
      let xyz = lip(p, at: t, pose: pose)
      guard xyz.z > 0.1 else { return nil }
      let pixel = setup.project(xyz)
      return SIMD2(pixel.x, pixel.y) * 2 + 0.5
    }
    var p = seed
    for _ in 0..<12 {
      var fit = Fit(seed.count)
      var squaredError = 0.0, peak = 0.0
      for row in points {
        guard let predicted = project(p, row.seconds) else { return nil }
        let difference = row.point - predicted
        let error = simd_length(difference)
        squaredError += error * error
        peak = max(peak, error)
        let sigma = row.paired ? 4.0 : 9.0
        var derivatives = [SIMD2<Double>]()
        for k in p.indices {
          var moved = p
          moved[k] += scales[k] * 0.0001
          guard let xy = project(moved, row.seconds) else { return nil }
          derivatives.append((xy - predicted) / 0.0001)
        }
        for axis in 0...1 {
          let j = derivatives.map { $0[axis] }
          var target = difference[axis]
          for k in p.indices { target += j[k] * (p[k] - seed[k]) / scales[k] }
          let w = 1 / hypot(1, difference[axis] / sigma)
          fit.add(j, residual: target, weight: w / (sigma * sigma))
        }
      }
      guard let result = fit.solve() else { return nil }
      let shift = result.value
      let next = seed.indices.map { seed[$0] + scales[$0] * shift[$0] }
      guard p.indices.allSatisfy({ ranges[$0].contains(next[$0]) }) else { return nil }
      if p.indices.allSatisfy({ abs(p[$0] - next[$0]) <= 0.002 * scales[$0] }) {
        let uncertainty = result.sensitivity * scales[0]
        guard uncertainty <= 9, peak <= 25, squaredError <= 144 * Double(points.count),
          abs(next[0] - delivery.speed) <= 18 else { return nil }
        // Both use the same footage. Limit the contribution of specular cues.
        let prior = max(3, delivery.speedError)
        let sigma = max(5, uncertainty)
        let gain = min(0.5, prior * prior / (prior * prior + sigma * sigma))
        return delivery.speed + gain * min(12, max(-12, next[0] - delivery.speed))
      }
      p = next
    }
    return nil
  }
}

extension StrikeBurst {
  // Connected moving highlights on the two ends of the cavity. Isolated
  // glints receive lower weight and cannot support a track by themselves.
  fileprivate func highlight(
    _ frame: Frame, background: [UInt8], setup: Calibration, pose: Pose
  ) -> TrailContact.Highlight? {
    guard (-0.023 ... -0.0004).contains(frame.seconds) else { return nil }
    let p = TrailContact.lip([80, 0, -3, 1.5, 57, 0, 0], at: frame.seconds, pose: pose)
    guard p.z > 0.1 else { return nil }
    let scale = 2 * setup.focal / p.z
    let c = setup.project(p)
    let x = 2 * c.x + 0.5 - Double(x0), y = 2 * c.y + 0.5 - Double(y0)
    guard (150...2500).contains(scale), (0..<Double(width)).contains(x),
      (0..<Double(height)).contains(y) else { return nil }
    let left = max(0, Int(x - 0.17 * scale)), top = max(0, Int(y - 0.14 * scale))
    let w = min(width, Int(x + 0.17 * scale)) - left
    let h = min(height, Int(y + 0.14 * scale)) - top
    var active = [Bool](repeating: false, count: w * h)
    for j in 0..<h {
      for i in 0..<w {
        let k = (j + top) * width + i + left
        active[j * w + i] = frame.image[k] > 217 && Int(frame.image[k]) > Int(background[k]) + 20
      }
    }
    var candidates = [(point: SIMD2<Double>, area: Double)]()
    var queue = [Int]()
    for index in active.indices where active[index] {
      queue.removeAll(keepingCapacity: true)
      queue.append(index)
      active[index] = false
      var xMin = w, yMin = h, xMax = 0, yMax = 0, count = 0
      var sum = SIMD2<Double>.zero
      while count < queue.count {
        let current = queue[count]
        count += 1
        let i = current % w, j = current / w
        xMin = min(xMin, i)
        xMax = max(xMax, i)
        yMin = min(yMin, j)
        yMax = max(yMax, j)
        sum += SIMD2(Double(i), Double(j))
        for v in max(0, j - 1)...min(h - 1, j + 1) {
          for u in max(0, i - 1)...min(w - 1, i + 1) where active[v * w + u] {
            active[v * w + u] = false
            queue.append(v * w + u)
          }
        }
      }
      let dx = Double(xMax - xMin + 1), dy = Double(yMax - yMin + 1)
      guard count >= 10, dx >= 0.75 * dy, dx <= 0.08 * scale, dy <= 0.02 * scale,
        xMin > 0, yMin > 0, xMax < w - 1, yMax < h - 1 else { continue }
      let center = sum / Double(count) + SIMD2(Double(left), Double(top))
      candidates.append((center, Double(count)))
      if candidates.count > 80 { return nil }
    }
    var best = 15.0, chosen: TrailContact.Highlight?
    for (i, a) in candidates.enumerated() {
      for b in candidates[i...] {
        let gap = simd_distance(a.point, b.point) / scale
        guard gap <= 0.052, abs(a.point.y - b.point.y) <= 0.017 * scale else { continue }
        let mid = (a.point + b.point) / 2
        let delta = (mid - SIMD2(x, y)) / (0.08 * scale)
        let area = gap == 0 ? a.area : a.area + b.area
        let score = area * exp(-0.5 * simd_length_squared(delta)) * (gap >= 0.018 ? 3 : 1)
        guard score > best else { continue }
        let point = mid + SIMD2(Double(x0), Double(y0))
        let t = frame.seconds + setup.readout * ((point.y + 0.5) / 1080 - 0.5)
        chosen = .init(seconds: t, point: point, paired: gap > 0.015)
        best = score
      }
    }
    return chosen
  }

  // Scan the projected lip and sole together. Each candidate must have
  // contrast on both boundaries, with stronger motion inside the outline.
  // A single bright line on the shaft cannot establish face height.
  func scanHeight(
    _ frame: Frame, background: [UInt8], upper: [SIMD2<Double>],
    lower: [SIMD2<Double>], derivative: SIMD2<Double>, seconds: Double
  ) -> TrailContact.Edge? {
    let scale = simd_length(derivative)
    guard scale.isFinite, scale >= 0.25, !upper.isEmpty, upper.count == lower.count,
      frame.image.count == width * height, background.count == width * height else { return nil }
    let direction = derivative / scale
    let origin = SIMD2(Double(x0), Double(y0))
    func change(_ p: SIMD2<Double>) -> Double {
      guard (0..<Double(width - 1)).contains(p.x), (0..<Double(self.height - 1)).contains(p.y)
      else { return 0 }
      return sample(frame.image, p.x, p.y) - sample(background, p.x, p.y)
    }
    func contrast(_ p: SIMD2<Double>, _ normal: SIMD2<Double>) -> Double {
      let inside = change(p - normal * 3)
      let outside = change(p + normal * 3)
      let step = abs(inside - outside) + 0.5 * (abs(inside) - abs(outside))
      return min(1, max(0, (step - 12) / 52))
    }
    var best = 0.0, bestHeight = 0.0
    // A moving head can drift several cm vertically across the approach
    // even when contact itself is inside the 34 mm usable face.
    let bound = min(60, 18 + abs(seconds) * 5000)
    for h in stride(from: -60.0, through: 60.0, by: 2) where abs(h) <= bound {
      let delta = derivative * h - origin
      var top = 0.0, bottom = 0.0
      for i in upper.indices {
        top += contrast(upper[i] + delta, -direction)
        bottom += contrast(lower[i] + delta, direction)
      }
      let score = sqrt(top * bottom) / Double(upper.count)
      if score > best {
        best = score
        bestHeight = h
      }
    }
    guard best > 0.20, abs(bestHeight) < bound - 1 else { return nil }
    return .init(seconds: seconds, offset: bestHeight, weight: best)
  }

  // Subpixel contrast along an outward normal. Requiring an inside-outside
  // step reduces response to a stationary mat line or an isolated reflection.
  fileprivate func profile(
    _ frame: Frame, background: [UInt8], point: SIMD2<Double>, normal: SIMD2<Double>
  ) -> (offset: Double, weight: Double)? {
    let local = point - SIMD2(Double(x0), Double(y0))
    guard (15..<Double(width - 16)).contains(local.x),
      (15..<Double(height - 16)).contains(local.y) else { return nil }
    var values = [Double]()
    for d in -14...14 {
      let p = local + normal * Double(d)
      values.append(sample(frame.image, p.x, p.y) - sample(background, p.x, p.y))
    }
    var mass = 0.0, weighted = 0.0, peak = 0.0
    for k in 4...24 {
      let d = Double(k - 14)
      let gradient = abs(values[k + 2] - values[k - 2])
      let step = abs(values[k - 4]) - abs(values[k + 4])
      let score = max(0, gradient + 0.4 * step - 10)
      let weight = score * score * exp(-d * d / 72)
      weighted += d * weight
      mass += weight
      peak = max(peak, score)
    }
    guard peak > 3, mass > 0 else { return nil }
    return (weighted / mass, min(1, (peak - 3) / 24))
  }
}

extension TrailContact {
  // A weak silhouette is only a search seed. Use independent, two-sided
  // extrapolation with a robust median over frame pairs. The actual update
  // still requires edge profiles on both sides of the ball. Never substitute
  // this fallback for an axis rejected by the original disagreement gate.
  static func contourSeed(_ samples: [Sample], original: Self) -> Self {
    guard original.disagreementMM == nil else { return original }
    func median(_ values: [Double]) -> Double? {
      guard !values.isEmpty else { return nil }
      let v = values.sorted()
      return (v[(v.count - 1) / 2] + v[v.count / 2]) / 2
    }
    func estimate(_ side: Double, _ axis: Int) -> Double? {
      let rows = samples.filter { (0.002...0.0165).contains(side * $0.seconds) }
      guard rows.count >= 2, let near = rows.map({ abs($0.seconds) }).min(), near < 0.0065
      else { return nil }
      var slopes = [Double]()
      for (i, a) in rows.enumerated() {
        for b in rows.dropFirst(i + 1) where b.seconds - a.seconds >= 0.003 {
          slopes.append((b.offset[axis] - a.offset[axis]) / (b.seconds - a.seconds))
        }
      }
      guard let slope = median(slopes), abs(slope) < 5000 else { return nil }
      let centers = rows.map { $0.offset[axis] - slope * $0.seconds }
      guard let intercept = median(centers),
        centers.filter({ abs($0 - intercept) <= 6 }).count >= 2 else { return nil }
      return intercept
    }
    func seed(_ axis: Int) -> Double? {
      guard let before = estimate(-1, axis), let after = estimate(1, axis),
        abs(before - after) <= (axis == 0 ? 8 : 6)
      else { return nil }
      let value = 0.5 * (before + after)
      return abs(value) <= (axis == 0 ? 32 : 17) ? value : nil
    }
    return Self(lateralMM: seed(0), heightMM: seed(1))
  }

  struct Edge {
    let seconds, offset, weight: Double
  }

  // A separate intercept on either side of impact catches disagreement
  // that a single smooth through-impact fit would hide. Limit profile drift
  // with a 13 mm per 10 ms prior and robustly downweight large residuals.
  static func strike(_ edges: [Edge], prior: Double?, vertical: Bool) -> Double? {
    let width = vertical ? 5.0 : 6.0
    let limit = vertical ? 17.0 : 32.0
    let agreement = vertical ? 6.0 : 8.0
    guard let prior, abs(prior) <= limit else { return nil }
    func intercept(_ sign: Double) -> Double? {
      let rows = edges.filter { (0.0015...0.013).contains(sign * $0.seconds) }
      let frames = Set(rows.map(\.seconds))
      guard frames.count >= 2, let first = frames.min(), let last = frames.max(),
        last - first >= 0.003, min(abs(first), abs(last)) <= 0.0065 else { return nil }
      var z = [0.0, 0.0]
      for _ in 0..<4 {
        var fit = Fit(2)
        for row in rows {
          let dt = row.seconds * 1300
          let residual = row.offset - width * z[0] - dt * z[1]
          let robust = row.weight / max(1, abs(residual) / 3)
          fit.add([width, dt], residual: row.offset, weight: robust / 9)
        }
        guard let result = fit.solve(), result.sensitivity < 0.98 else { return nil }
        z = result.value
      }
      return width * z[0]
    }
    guard let before = intercept(-1), let after = intercept(1),
      abs(before - after) <= agreement else { return nil }
    let updated = prior + min(width, max(-width, (before + after) * 0.5))
    return abs(updated) <= limit ? updated : nil
  }

  static func profileHeight(_ rows: [Edge]) -> Double? {
    func crossing(_ sign: Double) -> Double? {
      let frames = rows.filter { (0.0015...0.013).contains(sign * $0.seconds) }
      guard frames.count >= 2, let first = frames.first, let last = frames.last,
        last.seconds - first.seconds >= 0.003,
        min(abs(first.seconds), abs(last.seconds)) <= 0.0065 else { return nil }
      let total = frames.reduce(0) { $0 + $1.weight }
      let t = frames.reduce(0) { $0 + $1.seconds * $1.weight } / total
      let mean = frames.reduce(0) { $0 + $1.offset * $1.weight } / total
      var numerator = 0.0, variance = 0.0
      for row in frames {
        numerator += (row.offset - mean) * (row.seconds - t) * row.weight
        variance += (row.seconds - t) * (row.seconds - t) * row.weight
      }
      let slope = numerator / variance
      guard abs(slope) <= 5000,
        frames.allSatisfy({ abs($0.offset - mean - slope * ($0.seconds - t)) <= 6 })
      else { return nil }
      return mean - slope * t
    }
    guard let before = crossing(-1), let after = crossing(1),
      abs(before - after) <= 8, max(abs(before), abs(after)) <= 17 else { return nil }
    return (before + after) * 0.5
  }

  // Nominal lip, sole, toe and heel in millimetres along the clubface.
  // The pixel profile estimates a correction independently on each axis.
  fileprivate static func contours(
    burst: StrikeBurst, frames: [StrikeBurst.Frame], background: [UInt8],
    setup: Calibration, motion: Motion, prior: Self, samples: [Sample]
  ) -> IronEvidence {
    var evidence = IronEvidence()
    var scans = [Edge]()
    let edges: [(V3, V3, Bool, Double)] = [
      (V3(-6, -35, 15), V3(-6, 35, 27), true, -1),
      (V3(-19, -35, -16), V3(-19, 35, -16), true, 1),
      (V3(-15, 39, -14), V3(-8, 39, 23), false, 1),
      (V3(-15, -36, -13), V3(-10, -36, 12), false, -1),
    ]
    var horizontal = [Edge](), vertical = [Edge]()
    // A missing axis merely positions the search window. It never generates
    // a result or a measurement of center contact.
    let high = motion.high * (prior.heightMM ?? 0)
    let toe = motion.toe * (prior.lateralMM ?? 0)
    let shift = (high + toe + motion.normal * 2) / 1000
    let omega = motion.pose.right * -24 - motion.pose.up * 25
    for frame in frames where abs(frame.seconds) < 0.016 {
      var t = frame.seconds
      for _ in 0..<3 {
        let center = motion.position(t)
        guard center.z > 0.1 else { return evidence }
        t = frame.seconds + setup.readout * ((setup.project(center).y + 0.5) / 540 - 0.5)
      }
      guard (0.0015...0.013).contains(abs(t)) else { continue }
      let center = motion.position(t) - shift
      let rotation = simd_quatd(angle: t * simd_length(omega), axis: simd_normalize(omega))
      func model(_ point: V3) -> V3 {
        let surface = motion.toe * point.y + motion.high * point.z
        return center + rotation.act(surface + motion.normal * (10 + point.x)) / 1000
      }
      func project(_ p: V3) -> SIMD2<Double> {
        let uv = setup.project(p)
        return SIMD2(uv.x, uv.y) * 2 + 0.5
      }
      if prior.heightMM == nil, prior.disagreementMM == nil,
        let observed = samples.first(where: { abs($0.seconds - t) < 0.001 }) {
        let dx = (prior.lateralMM ?? 0) - observed.offset.x
        let lateral = motion.toe * (dx / 1000)
        func outline(_ edge: (V3, V3, Bool, Double)) -> [SIMD2<Double>] {
          (2...8).map { i in
            let p = edge.0 + (edge.1 - edge.0) * (Double(i) / 10)
            return project(model(p) + lateral)
          }
        }
        let gradient = project(center - motion.high * 0.001) - project(center)
        if let scan = burst.scanHeight(frame, background: background,
          upper: outline(edges[0]), lower: outline(edges[1]), derivative: gradient, seconds: t)
        {
          scans.append(scan)
        }
      }
      for (a, b, upright, sign) in edges {
        if (upright ? prior.heightMM : prior.lateralMM) == nil { continue }
        let axis = upright ? motion.high : motion.toe
        let tangent = project(model(b)) - project(model(a))
        guard simd_length(tangent) > 5 else { continue }
        var normal = simd_normalize(SIMD2(-tangent.y, tangent.x))
        if normal[upright ? 1 : 0] * sign < 0 { normal = -normal }
        var group = [Edge]()
        // Correlated samples along the same physical edge count at most once.
        for i in 1...9 {
          let p = model(a + (b - a) * (Double(i) / 10))
          let point = project(p)
          let derivative = simd_dot(project(p - axis * 0.001) - point, normal)
          guard abs(derivative) >= 0.25,
            let profile = burst.profile(frame, background: background, point: point, normal: normal)
          else { continue }
          group.append(Edge(seconds: t, offset: profile.offset / derivative,
            weight: profile.weight / 9))
        }
        guard group.reduce(0, { $0 + $1.weight }) >= 0.16 else { continue }
        if upright { vertical += group } else { horizontal += group }
      }
    }
    evidence.lateralMM = strike(horizontal, prior: prior.lateralMM, vertical: false)
    evidence.heightMM = strike(vertical, prior: prior.heightMM, vertical: true) ?? profileHeight(scans)
    if let side = evidence.lateralMM ?? prior.lateralMM, let high = evidence.heightMM ?? prior.heightMM,
      hypot(side / 32, high / 17) > 1.04
    { return IronEvidence() }
    return evidence
  }
}
