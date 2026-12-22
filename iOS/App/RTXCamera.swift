import AVFoundation
import Accelerate
import Foundation

enum RTXPack {
  private struct Manifest: Decodable {
    let version: Int
    let files: [String: String]
  }
  // The build validates each digest before code signing the immutable resources.
  static let installed: URL? = {
    guard let url = Bundle.main.resourceURL?.appendingPathComponent("RTX"),
      let data = try? Data(contentsOf: url.appendingPathComponent("manifest.json")),
      let manifest = try? JSONDecoder().decode(Manifest.self, from: data),
      manifest.version == 1, manifest.files.count == 32,
      manifest.files.keys.allSatisfy({ FileManager.default.fileExists(atPath:
        url.appendingPathComponent($0).path) })
    else { return nil }
    return url
  }()
  // The live 3D path needs independent trigger and contact classifiers.
  // Old launch regressors and their 32-file review pack are not prerequisites.
  static let temporalDirectory: URL? = {
    guard let url = Bundle.main.resourceURL?.appendingPathComponent("RTX"),
      let data = try? Data(contentsOf: url.appendingPathComponent("manifest.json")),
      let manifest = try? JSONDecoder().decode(Manifest.self, from: data),
      manifest.version == 1 else { return nil }
    let required = ["temporal/behind-temporal.bin", "temporal/behind-register.bin"]
    guard required.allSatisfy({ manifest.files[$0] != nil &&
      FileManager.default.fileExists(atPath: url.appendingPathComponent($0).path) }) else { return nil }
    return url
  }()

  static var directory: URL? {
    UserDefaults.standard.bool(forKey: "DimpleRTXDisabled") ? nil : installed
  }
}

enum RTXCrop {
  struct Box: Equatable {
    let left, top, side: Int
  }

  // Match temporal_real.crop_box. Pixel is in the 960×540 unrotated sensor space.
  static func box(_ anchor: Pixel, view: String) -> Box? {
    guard (0..<960).contains(anchor.x), (0..<540).contains(anchor.y),
      view == "behind" || view == "trail" else { return nil }
    let portrait = view == "behind"
    let side = portrait ? 300 : 384
    func origin(_ coord: Double, _ target: Double) -> Int {
      2 * Int((coord + 0.5 - (target + 0.5) * Double(side) / 384).rounded(.toNearestOrEven))
    }
    let left = origin(anchor.x, portrait ? 108 : 90)
    let top = origin(anchor.y, portrait ? 95 : 114)
    guard left >= 0, top >= 0, left + side <= 1920, top + side <= 1080 else { return nil }
    return Box(left: left, top: top, side: side)
  }

  static func rgb(_ pixel: CVPixelBuffer, anchor: Pixel, view: String) -> [UInt8]? {
    guard let b = box(anchor, view: view),
      CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferGetWidth(pixel) == 1920, CVPixelBufferGetHeight(pixel) == 1080,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(pixel) else { return nil }
    let stride = CVPixelBufferGetBytesPerRow(pixel)
    var input = vImage_Buffer(data: base.advanced(by: b.top * stride + b.left * 4),
      height: UInt(b.side), width: UInt(b.side), rowBytes: stride)
    let portrait = view == "behind"
    var scaled = [UInt8](repeating: 0, count: 192 * 192 * 4)
    return scaled.withUnsafeMutableBytes { bytes -> [UInt8]? in
      var output = vImage_Buffer(data: bytes.baseAddress, height: 192, width: 192, rowBytes: 768)
      guard vImageScale_ARGB8888(&input, &output, nil, vImage_Flags(kvImageDoNotTile)) == 0
      else { return nil }
      return [UInt8](unsafeUninitializedCapacity: 192 * 192 * 3) { rgb, count in
        for y in 0..<192 {
          for x in 0..<192 {
            let i = (192 * y + x) * 4
            let j = (portrait ? 192 * x + 191 - y : 192 * y + x) * 3
            rgb[j] = bytes[i + 2]
            rgb[j + 1] = bytes[i + 1]
            rgb[j + 2] = bytes[i]
          }
        }
        count = 192 * 192 * 3
      }
    }
  }

  static func lead(_ data: Data, anchor: Pixel, direction: Double) -> [UInt8]? {
    guard data.count == 960 * 540 else { return nil }
    return data.withUnsafeBytes { raw in
      guard let start = raw.bindMemory(to: UInt8.self).baseAddress else { return nil }
      return StrikeProcessor.leadCrop(start, stride: 960, x: anchor.x, y: anchor.y,
        direction: direction)
    }
  }
}

/// A frozen estimate from the observed frames. Missing objects stay missing. Coordinates
/// are crop pixels, times are relative to fitted impact and the third value is confidence.
struct RTXReading: Codable, Equatable {
  struct Point: Codable, Equatable {
    let seconds, x, y, confidence: Double
  }
  let view: String
  let club: String
  let teeMM, registration: Double
  let balls, heads: [Point]
  let estimates: [String: Double]
  var method: String?
  var leadEvidence: StrikeBallML.LeadEvidence?
  var used: Bool { method != nil }

  // The head arcs back across the image behind the golfer. Test the segment at
  // contact, not a straight chord drawn across the entire pass. A ball may leave
  // the close-up before the next exposure. In that case delivery alone is usable
  // only alongside an independently solved, scored full-sensor launch.
  static func supported(balls: [Point], heads: [Point], view: String) -> Bool {
    let contact = heads.filter { abs($0.seconds) * 240 <= 2.51 }
    guard moving(contact, minimum: 6), contact.contains(where: { $0.seconds <= 0.0025 }),
      contact.contains(where: { $0.seconds >= -0.0025 }) else { return false }
    if balls.count >= 2 { return moving(balls, minimum: 4) }
    return (view == "trail" || view == "lead")
      && contact.filter { $0.confidence >= 0.65 }.count >= 3
  }

  static func moving(_ points: [Point], minimum: Double) -> Bool {
    guard points.count >= 2, let first = points.first, let last = points.last,
      points.allSatisfy({ (0..<192).contains($0.x) && (0..<192).contains($0.y)
        && (0...1).contains($0.confidence) && $0.seconds.isFinite }) else { return false }
    let dx = last.x - first.x
    let dy = last.y - first.y
    let length = hypot(dx, dy)
    guard length >= minimum else { return false }
    var prior = first
    for point in points.dropFirst() {
      let u = point.x - prior.x
      let v = point.y - prior.y
      guard point.seconds > prior.seconds, (u * dx + v * dy) / length >= -3 else { return false }
      prior = point
    }
    return true
  }
}

/// One serialized worker, separate from the camera queues and SwiftUI. Retain only
/// the current view's networks. A change of position releases the previous set.
actor RTXInference {
  static let shared = RTXInference()
  struct Frame {
    let time: Double
    let rgb: [UInt8]
  }
  private struct Models {
    let view: String
    let detector: RTXBallDetector
    let encoder: RTXJointEncoder
    let registration: RTXRegistration
    let metrics: RTXMeasurements
    init(_ url: URL, view: String) throws {
      self.view = view
      detector = try RTXBallDetector(directory: url, view: view)
      encoder = try RTXJointEncoder(directory: url)
      registration = try RTXRegistration(directory: url, view: view)
      metrics = try RTXMeasurements(directory: url, view: view)
    }
  }
  private var models: Models?

  func movie(_ url: URL, view: String, anchor: Pixel, impact: Double, club: String,
    teeMM: Double) async -> RTXReading? {
    guard RTXPack.directory != nil,
      let burst = await burst(url, view: view, anchor: anchor, impact: impact)
    else { return nil }
    let target = view == "behind" ? Pixel(96, 108) : Pixel(90, 114)
    return try? read(burst, impact: impact, view: view, target: target, club: club, teeMM: teeMM)
  }

  /// Keep the sensor crop and timestamp origin identical for contact and launch analysis.
  func burst(_ url: URL, view: String, anchor: Pixel, impact: Double) async -> [Frame]? {
    guard !Task.isCancelled, impact.isFinite, impact > 0,
      RTXCrop.box(anchor, view: view) != nil else { return nil }
    let asset = AVURLAsset(url: url)
    guard let track = try? await asset.loadTracks(withMediaType: .video).first,
      let reader = try? AVAssetReader(asset: asset) else { return nil }
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { return nil }
    reader.add(output)
    // Portrait timestamps start at the first recorded frame. Trail's estimator
    // retains asset PTS directly, including any initial edit.
    let start: Double
    if view == "behind" {
      guard let origin = try? await track.load(.timeRange).start.seconds, origin.isFinite
      else { return nil }
      start = origin
    } else { start = 0 }
    reader.timeRange = CMTimeRange(start: CMTime(seconds: max(0, start + impact - 0.095),
      preferredTimescale: 60000), duration: CMTime(seconds: 0.145, preferredTimescale: 60000))
    guard reader.startReading() else { return nil }
    defer { reader.cancelReading() }
    var burst = [Frame]()
    while let sample = output.copyNextSampleBuffer() {
      guard !Task.isCancelled, burst.count < 48,
        let pixel = CMSampleBufferGetImageBuffer(sample),
        let rgb = RTXCrop.rgb(pixel, anchor: anchor, view: view) else { return nil }
      burst.append(Frame(time: CMSampleBufferGetPresentationTimeStamp(sample).seconds - start, rgb: rgb))
    }
    guard reader.status == .completed else { return nil }
    return burst
  }

  func lead(_ capture: StrikeCapture, impact: Double) -> RTXReading? {
    guard RTXPack.directory != nil, !capture.close, capture.foam == nil,
      capture.width == 960, capture.height == 540, let club = capture.club,
      let rest = capture.samples.first else { return nil }
    let anchor = Pixel(rest.x, rest.y)
    var frames = [Frame]()
    for sample in capture.frames where (-0.095...0.050).contains(sample.time - impact) {
      guard let image = RTXCrop.lead(sample.pixels, anchor: anchor, direction: capture.direction)
      else { return nil }
      frames.append(Frame(time: sample.time, rgb: image))
    }
    return try? read(frames, impact: impact, view: "lead", target: Pixel(96, 96), club: club,
      teeMM: Double(capture.placement?.teeMM ?? 0))
  }

  static func window(_ times: [Double], impact: Double) -> Int? {
    guard impact.isFinite, times.allSatisfy(\.isFinite),
      let k = times.indices.min(by: { abs(times[$0] - impact) < abs(times[$1] - impact) }),
      k >= 8, k + 8 < times.count, abs(times[k] - impact) * 240 <= 0.65 else { return nil }
    for i in (k - 7)...(k + 8) {
      guard abs((times[i] - times[i - 1]) * 240 - 1) <= 0.20,
        abs((times[i] - times[k]) * 240 - Double(i - k)) <= 0.25 else { return nil }
    }
    return k
  }

  func read(_ frames: [Frame], impact: Double, view: String, target: Pixel, club: String,
    teeMM: Double) throws -> RTXReading? {
    guard let folder = RTXPack.directory, let k = Self.window(frames.map(\.time), impact: impact)
    else { return nil }
    if models?.view != view { models = try Models(folder, view: view) }
    guard let models else { return nil }
    let pass = frames[(k - 7)...(k + 8)].map(\.rgb)
    guard let score = models.registration.probability(pass: pass),
      score >= models.registration.threshold else { return nil }
    let seated = frames[max(0, k - 18)].rgb
    guard let address = try models.detector.setup(rgb: seated, x: target.x, y: target.y)
    else { return nil }
    let joint = try models.encoder.track(reference: seated, frames: pass)
    let disks = try models.detector.track(reference: seated, frames: Array(pass.suffix(8)))
    guard joint.count == 16, disks.count == 8 else { return nil }
    var leadEvidence = view == "lead" ? StrikeBallML.LeadEvidence(
      address: SIMD3(address.x, address.y, address.diameter), confidence: address.confidence) : nil
    var balls = [RTXReading.Point]()
    var heads = [RTXReading.Point]()
    var tracks = [SIMD3<Double>?](repeating: nil, count: 8)
    for i in 0..<16 {
      let time = frames[k - 7 + i].time - impact
      if let head = joint[i].club {
        heads.append(.init(seconds: time, x: head.x, y: head.y, confidence: head.z))
      }
      guard i >= 8, let ball = disks[i - 8],
        hypot(ball.x - address.x, ball.y - address.y) > address.diameter * 0.55
      else { continue }
      guard let point = joint[i].ball else {
        // The ball rapidly shrinks in Behind. Only paired, same-frame agreement
        // can supplement a missing joint response. A disagreement stays rejected.
        if view == "behind", ball.confidence >= 0.5,
          RTXMeasurements.confirms(SIMD2(ball.x, ball.y), in: pass[i], seated: seated,
            address: SIMD3(address.x, address.y, address.diameter))
        {
          balls.append(.init(seconds: time, x: ball.x, y: ball.y, confidence: ball.confidence))
          tracks[i - 8] = SIMD3(ball.x, ball.y, ball.diameter)
        }
        continue
      }
      guard hypot(point.x - ball.x, point.y - ball.y) <= max(5, ball.diameter * 0.6)
      else { continue }
      if let sigma = ball.uncertainty {
        leadEvidence?.airborne.append(.init(seconds: time, x: ball.x, y: ball.y,
          diameter: ball.diameter, confidence: min(ball.confidence, point.z),
          jointError: hypot(point.x - ball.x, point.y - ball.y), sigma: sigma))
      }
      let weight = point.z / max(0.001, point.z + ball.confidence)
      let x = ball.x + weight * (point.x - ball.x)
      let y = ball.y + weight * (point.y - ball.y)
      balls.append(.init(seconds: time, x: x, y: y, confidence: min(ball.confidence, point.z)))
      tracks[i - 8] = SIMD3(x, y, ball.diameter)
    }
    guard RTXReading.supported(balls: balls, heads: heads, view: view),
      let values = models.metrics.infer(seated: seated, empty: nil, pass: pass,
        club: club, teeMM: teeMM, address: SIMD3(address.x, address.y, address.diameter),
        tracked: tracks), values.values.allSatisfy(\.isFinite) else { return nil }
    return RTXReading(view: view, club: club, teeMM: teeMM, registration: score,
      balls: balls, heads: heads, estimates: values, leadEvidence: leadEvidence)
  }
}
