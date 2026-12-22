import AVFoundation
import Accelerate
import CoreML

enum Assets {
  static func file(_ name: String) -> URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent("Fixtures/" + name)
  }
  static var hasDetector: Bool { FileManager.default.fileExists(atPath: file("BallNet.bin").path) }
  static func loadNetwork(_ name: String, units: MLComputeUnits) throws -> MLModel {
    try loadNetwork(at: file(name), units: units)
  }
  static func loadNetwork(at url: URL, units: MLComputeUnits) throws -> MLModel {
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(
      UUID().uuidString + ".mlmodel")
    try FileManager.default.copyItem(at: url, to: temp)
    defer { try? FileManager.default.removeItem(at: temp) }
    let compiled = try MLModel.compileModel(at: temp)
    defer { try? FileManager.default.removeItem(at: compiled) }
    let config = MLModelConfiguration()
    config.computeUnits = units
    return try MLModel(contentsOf: compiled, configuration: config)
  }

  // Offline command-line replay compiles this file without an iPhone model pack.
  static var rtxNativeDirectory: URL? {
    #if os(iOS)
      return RTXPack.directory?.appendingPathComponent("native")
    #else
      return nil
    #endif
  }

  static func replay(_ prefix: String = "") throws -> Calibration {
    try JSONDecoder().decode(Calibration.self, from: Data(contentsOf: file(prefix + "Replay.json")))
  }
}

// One instance per serial worker. Reuse storage between frames.
final class Detector {
  private let model: MLModel?
  private var image = [UInt8](repeating: 0, count: 960 * 540 * 4)
  private var localMean = [UInt8](repeating: 0, count: 960 * 540 * 4)
  private var bright = [UInt8](repeating: 0, count: 960 * 540)
  private var stack = [Int]()
  init(rtx: Bool = false) throws {
    if rtx {
      guard let directory = Assets.rtxNativeDirectory else {
        throw Issue("No native Trail detector installed.")
      }
      model = try Assets.loadNetwork(at: directory.appendingPathComponent("BallNet.bin"), units: .cpuOnly)
    } else if Assets.hasDetector {
      model = try Assets.loadNetwork("BallNet.bin", units: .cpuOnly)
    } else {
      model = nil
    }
  }

  static func resize(_ pixel: CVPixelBuffer, into image: inout [UInt8]) throws {
    guard CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA else {
      throw Issue("Expected a BGRA video buffer.")
    }
    CVPixelBufferLockBaseAddress(pixel, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    var src = vImage_Buffer(
      data: CVPixelBufferGetBaseAddress(pixel),
      height: vImagePixelCount(CVPixelBufferGetHeight(pixel)),
      width: vImagePixelCount(CVPixelBufferGetWidth(pixel)),
      rowBytes: CVPixelBufferGetBytesPerRow(pixel))
    let code = image.withUnsafeMutableBytes { raw -> vImage_Error in
      var dest = vImage_Buffer(data: raw.baseAddress, height: 540, width: 960, rowBytes: 3840)
      return vImageScale_ARGB8888(&src, &dest, nil, vImage_Flags(kvImageNoFlags))
    }
    if code != kvImageNoError { throw Issue("Frame resizing failed.") }
  }

  // Keep white highlights and look for local contrast in any color channel.
  // Only the proposal mask is filtered. BallNet and spin see the original RGB.
  private func candidates() throws -> [Pixel] {
    let code = image.withUnsafeMutableBytes { pixels in
      localMean.withUnsafeMutableBytes { means in
        var src = vImage_Buffer(data: pixels.baseAddress, height: 540, width: 960, rowBytes: 3840)
        var dst = vImage_Buffer(data: means.baseAddress, height: 540, width: 960, rowBytes: 3840)
        return vImageBoxConvolve_ARGB8888(
          &src, &dst, nil, 0, 0, 29, 29, nil, vImage_Flags(kvImageEdgeExtend))
      }
    }
    guard code == kvImageNoError else { throw Issue("Color contrast filter failed.") }
    for i in bright.indices {
      let j = i * 4
      let b = Int(image[j])
      let g = Int(image[j + 1])
      let r = Int(image[j + 2])
      let white = min(b, g, r) > 145
      let contrast =
        (b >= 82 && b - Int(localMean[j]) >= 34)
        || (g >= 82 && g - Int(localMean[j + 1]) >= 34)
        || (r >= 82 && r - Int(localMean[j + 2]) >= 34)
      bright[i] = white || contrast ? 1 : 0
    }
    var boxes = [(Int, Pixel)]()
    components { center, w, h, n in
      if n >= 10 && (3...28).contains(w) && (3...28).contains(h) && w <= 3 * h && h <= 3 * w {
        boxes.append((n, center))
      }
    }
    return boxes.sorted { $0.0 > $1.0 }.prefix(24).map { $0.1 }
  }

  private func components(_ visit: (Pixel, Int, Int, Int) -> Void) {
    for i in bright.indices where bright[i] != 0 {
      stack.removeAll(keepingCapacity: true)
      stack.append(i)
      bright[i] = 0
      var x0 = 960
      var x1 = 0
      var y0 = 540
      var y1 = 0
      var n = 0
      while let j = stack.popLast() {
        let x = j % 960
        let y = j / 960
        n += 1
        x0 = min(x0, x)
        x1 = max(x1, x)
        y0 = min(y0, y)
        y1 = max(y1, y)
        if x > 0 && bright[j - 1] != 0 {
          bright[j - 1] = 0
          stack.append(j - 1)
        }
        if x < 959 && bright[j + 1] != 0 {
          bright[j + 1] = 0
          stack.append(j + 1)
        }
        if y > 0 && bright[j - 960] != 0 {
          bright[j - 960] = 0
          stack.append(j - 960)
        }
        if y < 539 && bright[j + 960] != 0 {
          bright[j + 960] = 0
          stack.append(j + 960)
        }
      }
      let w = x1 - x0 + 1
      let h = y1 - y0 + 1
      visit(Pixel(Double(x1 + x0) / 2, Double(y1 + y0) / 2), w, h, n)
    }
  }

  // Bright surfaces can swallow a colored ball in the white mask. Look for
  // compact saturated disks separately, before applying the network's region limit.
  private struct Disk {
    let pixel: Pixel
    let diameter: Double
    let hue: SIMD3<Double>
  }
  private var restingDisk: Disk?

  private func coloredDisks() -> [Disk] {
    for i in bright.indices {
      let j = i * 4
      let b = Int(image[j])
      let g = Int(image[j + 1])
      let r = Int(image[j + 2])
      let peak = max(r, g, b)
      let spread = peak - min(r, g, b)
      bright[i] = peak >= 90 && spread >= 58 && spread * 5 >= peak * 2 ? 1 : 0
    }
    var disks = [Disk]()
    components { center, w, h, count in
      let size = max(w, h)
      guard (7...36).contains(size), min(w, h) * 4 >= size * 3,
        center.x > Double(size), center.x < 959 - Double(size),
        center.y > Double(size), center.y < 539 - Double(size)
      else { return }
      let fill = Double(count) / Double(w * h)
      guard (0.51...0.9).contains(fill) else { return }
      // Estimate hue from the interior, ignoring glints. Reject filled corners
      // and disconnected clutter by checking how well the silhouette fits a disk.
      let x0 = Int(center.x - Double(w - 1) / 2)
      let y0 = Int(center.y - Double(h - 1) / 2)
      var sum = SIMD3<Double>.zero
      var color = SIMD3<Double>.zero
      var interior = 0
      var outside = 0
      for row in y0..<(y0 + h) {
        for col in x0..<(x0 + w) {
          let dx = (Double(col) - center.x) / Double(w)
          let dy = (Double(row) - center.y) / Double(h)
          let r2 = dx * dx + dy * dy
          let j = (row * 960 + col) * 4
          let rgb = SIMD3(Double(image[j + 2]), Double(image[j + 1]), Double(image[j]))
          let spread = rgb.max() - rgb.min()
          guard rgb.max() >= 90, spread >= 58, spread >= rgb.max() * 0.4 else { continue }
          if r2 <= 0.13 {
            color += rgb
            sum += (rgb - rgb.min()) / spread
            interior += 1
          }
          if r2 > 0.30 { outside += 1 }
        }
      }
      guard interior * 4 >= w * h, outside * 20 <= count else { return }
      // Saturation alone can fragment turf into apparent disks. Require
      // a color boundary around the candidate, including on a textured mat.
      color /= Double(interior)
      var contrast = 0
      for i in 0..<16 {
        let angle = Double(i) * .pi / 8
        let x = Int((center.x + cos(angle) * Double(size) * 0.78).rounded())
        let y = Int((center.y + sin(angle) * Double(size) * 0.78).rounded())
        let j = (y * 960 + x) * 4
        let surround = SIMD3(Double(image[j + 2]), Double(image[j + 1]), Double(image[j]))
        if simd_abs(surround - color).max() >= 38 { contrast += 1 }
      }
      guard contrast >= 10 else { return }
      disks.append(Disk(pixel: center, diameter: Double(w + h) / 2, hue: sum / Double(interior)))
    }
    return disks
  }

  // On bright mats the absolute white mask can join the ball to the floor.
  // Reuse the 29 px means from candidates() to isolate neutral highlights
  // during placement, without changing the flight detector.
  private func whiteTeeDisks(driver: Bool) -> [(center: Pixel, width: Double)] {
    for i in bright.indices {
      let j = i * 4
      let low = min(image[j], image[j + 1], image[j + 2])
      let high = max(image[j], image[j + 1], image[j + 2])
      let floor = min(localMean[j], localMean[j + 1], localMean[j + 2])
      bright[i] = low >= 155 && high - low <= 45 && Int(low) - Int(floor) >= 28 ? 1 : 0
    }
    var disks = [(Pixel, Double)]()
    components { center, w, h, count in
      let size = max(w, h)
      // On a tee the lower cap can disappear in shadow. Allow a shorter
      // white region while retaining the fill and radial contrast tests.
      let shadowed = driver && w > h && h * 3 >= w * 2
      guard (7...28).contains(size), shadowed || min(w, h) * 4 >= size * 3,
        (0.56...0.9).contains(Double(count) / Double(w * h)),
        center.x >= Double(size), center.x < 959 - Double(size),
        center.y >= Double(size), center.y < 539 - Double(size)
      else { return }

      // Reject hollow markings and highlights along a stripe. Check the
      // interior against the surrounding mat around the whole circumference.
      var contrast = 0
      for i in 0..<16 {
        let angle = Double(i) * .pi / 8
        let dx = cos(angle) * Double(w)
        let dy = sin(angle) * Double(h)
        func whiteness(_ radius: Double) -> Int {
          let x = Int((center.x + dx * radius).rounded())
          let y = Int((center.y + dy * radius).rounded())
          let j = (y * 960 + x) * 4
          return Int(min(image[j], image[j + 1], image[j + 2]))
        }
        let inside = whiteness(0.25)
        if inside >= 155 && inside - whiteness(0.8) >= 38 { contrast += 1 }
      }
      if contrast >= 13 { disks.append((center, Double(w))) }
    }
    return disks
  }

  func teeCandidates(_ pixel: CVPixelBuffer, driver: Bool = false) throws -> [Pixel] {
    let neural = try detections(pixel, at: 0, readout: 0)
    let points = coloredDisks().map(\.pixel) + neural.map(\.pixel)
    let white = whiteTeeDisks(driver: driver)
    // Preserve the existing center when both detectors see the same ball.
    let all = points + white.map(\.center).filter { !BallAlignment.verified(points, at: $0) }
    guard driver else { return all }
    // A colored tee or its reflection can be a stronger detection than the
    // ball itself. Discard only the support directly under a visible white disk.
    return all.filter { point in
      !white.contains { disk in
        let below = (point.y - disk.center.y) / disk.width
        return (0.7...2.25).contains(below) && abs(point.x - disk.center.x) <= disk.width / 2
      }
    }
  }

  // Only extend a flight with disks matching a ball actually seen at rest.
  private func addColorTrack(
    to result: inout [Detection], rest: Pixel, time: Double, readout: Double
  ) {
    let disks = coloredDisks()
    if restingDisk == nil {
      restingDisk = disks.filter { $0.pixel.distance(rest) < 6 }.min {
        $0.pixel.distance(rest) < $1.pixel.distance(rest)
      }
    }
    guard let reference = restingDisk else { return }
    for d in disks {
      // Rank geometry-only matches below every accepted BallNet prediction.
      guard simd_distance(d.hue, reference.hue) < 0.32, d.diameter <= reference.diameter + 3,
        d.diameter >= reference.diameter * 0.38,
        !result.contains(where: { $0.pixel.distance(d.pixel) < 5 })
      else { continue }
      result.append(
        Detection(
          pixel: d.pixel, diameter: d.diameter,
          time: time + readout * ((d.pixel.y + 0.5) / 540 - 0.5), probability: 0.6))
    }
  }

  // A saturated ball can become a pale streak during a long indoor exposure.
  // Restrict these candidates to flight analysis after a strict tee match.
  func motionCandidates(_ normal: [Detection], rest: Pixel, time: Double, readout: Double)
    -> [Detection]
  {
    guard let reference = restingDisk else { return [] }
    if normal.contains(where: { $0.pixel.distance(rest) < 6 }) { return normal }
    let hue = reference.hue
    for i in bright.indices {
      let j = i * 4
      let r = Int(image[j + 2])
      let g = Int(image[j + 1])
      let b = Int(image[j])
      let low = min(r, g, b)
      let peak = max(r, g, b)
      let range = peak - low
      guard range >= 46, peak >= 85 else {
        bright[i] = 0
        continue
      }
      let v = SIMD3(Double(r - low), Double(g - low), Double(b - low))
      bright[i] = simd_abs(v - hue * Double(range)).max() < 0.28 * Double(range) ? 1 : 0
    }
    var result = [Detection]()
    components { center, w, h, count in
      let width = Double(min(w, h))
      let length = Double(max(w, h))
      let distance = center.distance(rest)
      guard center.y < rest.y - 2, distance > 7, width >= max(4, reference.diameter * 0.30),
        width <= reference.diameter + 3, length <= min(54, width * 3.5),
        Double(count) >= Double(w * h) * 0.44
      else { return }
      // Motion blur stretches the silhouette along the outgoing ray.
      // Use its short dimension for scale, not the length of the streak.
      if length > width * 1.45 {
        let along = h > w ? abs(center.y - rest.y) : abs(center.x - rest.x)
        guard along > distance * 0.7 else { return }
      }
      result.append(
        Detection(
          pixel: center, diameter: width, time: time + readout * ((center.y + 0.5) / 540 - 0.5),
          probability: 0.55))
    }
    // At equal color confidence, begin with the candidate nearest the tee.
    return result.sorted { $0.pixel.distance(rest) < $1.pixel.distance(rest) }
  }

  func scaledMotion(_ track: [Detection], calibration: Calibration) -> [Detection] {
    guard let reference = restingDisk, let pose = try? calibration.solve() else { return [] }
    // Compare relative size change. Chroma thresholds can expand the visible
    // edge of the ball. Anchor the color widths to its known diameter at rest.
    let scale = 2 * calibration.ballRadius * calibration.focal / pose.center.z / reference.diameter
    guard (0.75...1.25).contains(scale) else { return [] }
    return track.map { point in
      var d = point
      d.diameter *= scale
      return d
    }
  }

  func detections(_ pixel: CVPixelBuffer, at time: Double, readout: Double, rest: Pixel? = nil)
    throws -> [Detection]
  {
    try Self.resize(pixel, into: &image)
    var result = [Detection]()
    for center in try candidates() {
      let cx = Int(center.x.rounded())
      let cy = Int(center.y.rounded())
      var p = Pixel(Double(cx) - 0.5, Double(cy) - 0.5)
      var d = 13.0
      var score = 0.5
      if let model {
        let tensor = try MLMultiArray(shape: [1, 3, 32, 32], dataType: .float32)
        let buf = tensor.dataPointer.assumingMemoryBound(to: Float.self)
        for y in 0..<32 {
          for x in 0..<32 {
            let offset = (max(0, min(539, cy + y - 16)) * 960 + max(0, min(959, cx + x - 16))) * 4
            let j = y * 32 + x
            buf[j] = Float(image[offset + 2])
            buf[1024 + j] = Float(image[offset + 1])
            buf[2048 + j] = Float(image[offset])
          }
        }
        let out = try model.prediction(
          from: MLDictionaryFeatureProvider(dictionary: ["patch": tensor]))
        guard let values = out.featureValue(for: "result")?.multiArrayValue, values.count == 4
        else { throw Issue("Invalid BallNet output.") }
        score = 1 / (1 + exp(-values[0].doubleValue))
        p.x += 4 * values[1].doubleValue
        p.y += 4 * values[2].doubleValue
        d = 11 + 6 * values[3].doubleValue
        guard score >= 0.65, d > 3, d < 26 else { continue }
      }
      result.append(
        Detection(
          pixel: p, diameter: d, time: time + readout * ((p.y + 0.5) / 540 - 0.5),
          probability: score))
    }
    if let rest { addColorTrack(to: &result, rest: rest, time: time, readout: readout) }
    return result
  }
}

struct Analysis: Codable {
  var times: [Double]
  var track: [Detection]
  var launch: Launch?
  var status: String
  var spin: SpinReading?
  var regulationProjection: RegulationProjection?
  var detectorName: String?
  var specializedTrack: Bool?
  var priorSpin: SpinReading?
  var toeEstimateMM: Double?
  var contrastCheck: Launch?
  var driverRecovery: Bool?
  var originalDriverLaunch: Launch?
  // End of the four matched detector frames. Later contrast observations
  // can overlap a separate, slower track such as the club follow-through.
  var departureConfirmedAt: TimeInterval?
  var replacedTrailLaunch: Launch?

  // A recovery after a dense no-read must not suppress a plausible patch
  // or original-pack fit. Prefer the confirmed track only for late motion.
  var needsFallback: Bool {
    launch == nil || (departureConfirmedAt != nil && replacedTrailLaunch == nil)
  }

  func choosingFallback(_ alternative: Analysis) -> Analysis {
    guard departureConfirmedAt != nil, launch != nil else { return alternative }
    guard let other = alternative.launch else { return self }
    guard ContrastTrack.needsConfirmation(
      departureEnd: departureConfirmedAt, selected: alternative.track, launch: other) else { return alternative }
    var retained = self
    retained.replacedTrailLaunch = other
    return retained
  }

  var rotationWindows: Int?
  var strongRotationWindows: Int?
  var contrastAssessment: String {
    guard let a = launch, let b = contrastCheck else { return "Experimental check only · unscored" }
    let agrees = abs(a.mph - b.mph) <= 3 && abs(a.elevation - b.elevation) <= 1.5
      && abs(a.direction - b.direction) <= 1.5
    return agrees ? "Both tracks agree within 3 mph and 1.5°."
      : "Tracks disagree. Review the video. The check does not change scoring."
  }
  // Keep the original pre-impact network reading separate from the fitted
  // regulation impact. Both are optional for previously saved shots.
  var clubDelivery: ClubImpact.Delivery?
  // Partial club evidence must never unlock a complete delivery or foam score.
  var partialClubMPH: Double?
  var partialClubErrorMPH: Double?
  var diagnosticSpin: SpinReading?
  // Predicted absolute errors in degrees for a supported pre-impact track.
  // The corresponding speed error in mph lives on clubDelivery.
  var clubPathError, clubAttackError: Double?
  var contactDisagreementMM: SIMD2<Double>?
  // Supplementary image estimates before any historical correction.
  var ironSpeedMPH, ironLateralMM, ironHeightMM: Double?
  var horizontalDelivery: HorizontalDelivery?
  var projectionClub: String?
  #if os(iOS)
    var live3D: LiveBall3D?
  #endif
}

protocol BurstDetector: AnyObject {
  func detections(_ buffer: CVPixelBuffer, at time: Double, readout: Double) throws -> [Detection]
}

extension TrajectoryDetector: BurstDetector {}

enum Analyzer {
  static func analyze(
    _ url: URL, calibration: Calibration, impactWindow: Bool = false, driver: Bool = false,
    rtx: Bool = false
  ) async throws
    -> Analysis
  {
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("Video has no frames.")
    }
    let duration = try await asset.load(.duration).seconds
    let fps = try await track.load(.nominalFrameRate)
    // Retry with the original models only if the new pair and its patch detector
    // both failed to yield a fitted launch. Each attempt owns its complete track.
    var recovered: Analysis?
    if rtx, calibration.foam == nil, (230...250).contains(fps), Assets.rtxNativeDirectory != nil {
      if let fitted = try? await attempt(
        asset, track, calibration, duration: duration, fps: fps, impactWindow: impactWindow,
        driver: driver, rtx: true), fitted.launch != nil
      {
        if !fitted.needsFallback { return fitted }
        recovered = fitted
      }
      try Task.checkCancellation()
    }
    let original = try await attempt(
      asset, track, calibration, duration: duration, fps: fps, impactWindow: impactWindow,
      driver: driver, rtx: false)
    return recovered?.choosingFallback(original) ?? original
  }

  private static func attempt(
    _ asset: AVURLAsset, _ track: AVAssetTrack, _ calibration: Calibration, duration: Double,
    fps: Float, impactWindow: Bool, driver: Bool, rtx: Bool
  ) async throws -> Analysis {
    let hasDetector = rtx || Assets.hasDetector
    let tryDriver =
      driver && hasDetector && calibration.foam == nil && impactWindow
      && (230...250).contains(fps)
    if impactWindow, hasDetector,
      let window = TrajectoryWindow(
        duration: duration, fps: fps),
      let detector = try? TrajectoryDetector(rtx: rtx)
    {
      // Use the patch detector from the same pack when a dense track fails.
      if let reading = try? await run(
        asset, track, calibration, start: window.start,
        end: window.end, trajectory: detector, duration: duration, driver: tryDriver, rtx: rtx)
      {
        if !reading.needsFallback { return reading }
        try Task.checkCancellation()
        var fallback = try await run(
          asset, track, calibration, start: duration - 0.42, end: .infinity, trajectory: nil,
          duration: tryDriver ? duration : nil, driver: tryDriver, rtx: rtx)
        if !tryDriver { fallback.contrastCheck = reading.contrastCheck }
        return reading.choosingFallback(fallback)
      }
      try Task.checkCancellation()
    }
    return try await run(
      asset, track, calibration, start: impactWindow ? duration - 0.42 : 0,
      end: .infinity, trajectory: nil, duration: tryDriver ? duration : nil, driver: tryDriver, rtx: rtx)
  }

  private static func departureContrast(
    _ asset: AVURLAsset, _ track: AVAssetTrack, duration: Double
  ) throws -> ContrastTrack {
    var contrast = ContrastTrack()
    guard let reader = try? AVAssetReader(asset: asset) else { return contrast }
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { return contrast }
    reader.add(output)
    // ContrastTrack needs a background 64–66 frames before the end and
    // outgoing observations 40–57 frames before the end.
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: max(0, duration - 0.29), preferredTimescale: 60000),
      duration: CMTime(seconds: 0.14, preferredTimescale: 60000))
    guard reader.startReading() else { return contrast }
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
      let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      contrast.observe(buffer, time: time, duration: duration)
    }
    return reader.status == .completed ? contrast : ContrastTrack()
  }

  static func run(
    _ asset: AVURLAsset, _ track: AVAssetTrack,
    _ calibration: Calibration, start: Double, end: Double, trajectory: BurstDetector?,
    duration: Double? = nil, driver: Bool = false, rtx: Bool = false
  ) async throws -> Analysis {
    // Decode the complete clip so saved frame indices remain valid. Run the
    // detector only near the departure, which has 220 ms of post-roll.
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Unable to decode the video.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Cannot start video analysis.") }
    let useNetwork = rtx || Assets.hasDetector
    let detector = try trajectory == nil ? Detector(rtx: rtx) : nil
    var contrast = ContrastTrack()
    var tracker = Tracker(rest: calibration.ball)
    var motion = Tracker(rest: calibration.ball)
    var departure = [Detection]()
    let checkDeparture = trajectory is TrajectoryDetector && calibration.foam == nil
    var times = [Double]()
    var patches = [Double: BallPatch]()
    let models = SpinModels.current
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      guard time.isFinite, let buffer = CMSampleBufferGetImageBuffer(sample) else {
        throw Issue("Invalid frame timestamp.")
      }
      times.append(time)
      if let duration, calibration.foam == nil, driver || calibration.screenEdge == true {
        contrast.observe(buffer, time: time, duration: duration)
      }
      if useNetwork && time >= start && time < end {
        let detections = try autoreleasepool { () throws -> [Detection] in
          if let trajectory {
            return try trajectory.detections(buffer, at: time, readout: calibration.readout)
          }
          guard let detector else { return [] }
          let hits = try detector.detections(
            buffer, at: time, readout: calibration.readout, rest: calibration.ball)
          let moving = detector.motionCandidates(
            hits, rest: calibration.ball, time: time, readout: calibration.readout)
          motion.observe(moving, at: time)
          return hits
        }
        tracker.observe(detections, at: time)
        // The longest track can be a later reflection. Preserve the first
        // short, fast track while the tracker still has its original lock.
        if checkDeparture, let duration, departure.isEmpty,
          ContrastTrack.fastDeparture(tracker.path, duration: duration)
        {
          departure = tracker.path
        }
        if models != nil, let latest = tracker.path.last, tracker.path.count <= 16,
          patches[latest.time] == nil,
          detections.contains(where: { $0.time == latest.time && $0.pixel == latest.pixel }),
          let patch = BallPatch(buffer, latest)
        {
          patches[latest.time] = patch
          if patches.count > 40 {
            let keep = Set((tracker.path.prefix(16) + tracker.best.prefix(16)).map { $0.time })
            patches = patches.filter { keep.contains($0.key) }
          }
        }
      }
    }
    guard reader.status == .completed, times.count >= 5 else {
      throw reader.error ?? Issue("Recording too short.")
    }
    var result = Estimator.fit(tracker.best, calibration)
    let scaled = detector?.scaledMotion(motion.best, calibration: calibration) ?? []
    if result == nil, scaled.count >= 8, let launch = Estimator.fit(scaled, calibration) {
      motion.best = scaled
      tracker = motion
      result = launch
      // Streaks cannot support a surface-rotation measurement.
      patches.removeAll()
    }
    var recovered = false
    let firstFit = result
    var comparison: Launch?
    if driver, let duration {
      let path = contrast.linked(rest: calibration.ball, readout: calibration.readout)
      if path.count >= 9, let fit = Estimator.fitCenters(path, calibration),
        fit.medianPixelError < 1
      {
        // Give the original fallback a chance before rescuing a missing launch.
        if (trajectory == nil || result != nil),
          ContrastTrack.recoversDriver(
            primary: result, alternative: fit, points: path, duration: duration)
        {
          tracker.best = path
          result = fit
          recovered = true
          // Optical patches from a different trajectory cannot establish spin.
          patches.removeAll()
        } else { comparison = fit }
      }
    } else {
      comparison = contrast.estimate(calibration)
    }
    var recoveredDeparture = false
    if let duration, ContrastTrack.needsConfirmation(
      departureEnd: departure.last?.time, selected: tracker.best, launch: result)
    {
      // Decode only the small confirmation window when the original
      // detector lost a fast departure. Keep the usual path cost unchanged.
      if !driver && calibration.screenEdge != true {
        contrast = try departureContrast(asset, track, duration: duration)
      }
      if let recovery = contrast.confirmedLaunch(
        departure: departure, calibration: calibration, duration: duration)
      {
        tracker.best = recovery.path
        result = recovery.launch
        recoveredDeparture = true
        // The diagnostic fit may be this very path. Never count it twice.
        comparison = nil
        // Optical patches belong to the previous path.
        patches.removeAll()
      }
    }
    let reason =
      !useNetwork
      ? "Collection only · no model"
      : result == nil ? "No reliable flight" : "Launch from video"
    var votes = [SpinVote?]()
    if let result, let models {
      votes = RotationFit.votes(
        tracker.best.compactMap { patches[$0.time] }, launch: result, setup: calibration,
        ranker: models.optical)
    }
    let spin = AutomaticSpin.resolve(
      launch: result, foam: calibration.foam, windows: votes, models: models,
      opticalOnly: calibration.opticalOnly == true)
    var status = reason
    if result != nil && spin.source == .unavailable {
      if calibration.opticalOnly == true {
        status = "No optical spin · launch saved"
      } else if driver, let result {
        status = String(format: "%.1f mph · saved without spin · unscored", result.mph)
      }
    }
    let detectorName = recoveredDeparture ? "Confirmed fast departure"
      : (trajectory != nil ? "DenseBall + PrecisionNet" : "BallNet")
    let source = rtx ? "RTX Trail · " + detectorName : detectorName
    return Analysis(
      times: times, track: tracker.best, launch: result, status: status, spin: spin,
      detectorName: recovered ? "Driver recovery" : (useNetwork ? source : nil),
      contrastCheck: comparison, driverRecovery: recovered ? true : nil,
      originalDriverLaunch: recovered ? firstFit : nil,
      departureConfirmedAt: recoveredDeparture ? departure.last?.time : nil,
      replacedTrailLaunch: recoveredDeparture ? firstFit : nil,
      rotationWindows: result != nil && models != nil ? votes.count : nil,
      strongRotationWindows: votes.compactMap { $0 }.filter { $0.score >= 0.7 }.count)
  }
}
