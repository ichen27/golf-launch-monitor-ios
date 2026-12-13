import AVFoundation
import Accelerate
import CoreML
import UIKit

enum Assets {
  static func file(_ name: String) -> URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent("Fixtures/" + name)
  }
  static var hasDetector: Bool { FileManager.default.fileExists(atPath: file("BallNet.bin").path) }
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
  init() throws {
    if Assets.hasDetector {
      let temp = FileManager.default.temporaryDirectory.appendingPathComponent(
        UUID().uuidString + ".mlmodel")
      try FileManager.default.copyItem(at: Assets.file("BallNet.bin"), to: temp)
      defer { try? FileManager.default.removeItem(at: temp) }
      let compiled = try MLModel.compileModel(at: temp)
      defer { try? FileManager.default.removeItem(at: compiled) }
      let config = MLModelConfiguration()
      config.computeUnits = .cpuOnly
      model = try MLModel(contentsOf: compiled, configuration: config)
    } else {
      model = nil
    }
  }

  private func resize(_ pixel: CVPixelBuffer) throws {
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
    var boxes = [(Int, Pixel)]()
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
      if n >= 10 && (3...28).contains(w) && (3...28).contains(h) && w <= 3 * h && h <= 3 * w {
        boxes.append((n, Pixel(Double(x1 + x0) / 2, Double(y1 + y0) / 2)))
      }
    }
    return boxes.sorted { $0.0 > $1.0 }.prefix(24).map { $0.1 }
  }

  func detections(_ pixel: CVPixelBuffer, at time: Double, readout: Double) throws -> [Detection] {
    try resize(pixel)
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
}

enum Analyzer {
  static func analyze(_ url: URL, calibration: Calibration, impactWindow: Bool = false) async throws
    -> Analysis
  {
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("Video has no frames.")
    }
    // Decode the complete clip so saved frame indices remain valid. Run the
    // detector only near the departure, which has 220 ms of post-roll.
    let scanStart = impactWindow ? try await asset.load(.duration).seconds - 0.42 : 0
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Unable to decode the video.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Cannot start video analysis.") }
    let useNetwork = Assets.hasDetector
    let detector = try Detector()
    var tracker = Tracker(rest: calibration.ball)
    var times = [Double]()
    var patches = [Double: BallPatch]()
    let models = SpinModels.current
    while let sample = output.copyNextSampleBuffer() {
      let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      guard time.isFinite, let buffer = CMSampleBufferGetImageBuffer(sample) else {
        throw Issue("Invalid frame timestamp.")
      }
      times.append(time)
      if useNetwork && time >= scanStart {
        let detections = try autoreleasepool {
          try detector.detections(buffer, at: time, readout: calibration.readout)
        }
        tracker.observe(detections, at: time)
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
    let result = Estimator.fit(tracker.best, calibration)
    let reason =
      !useNetwork
      ? "Collection only · no model"
      : result == nil ? "No reliable flight" : "Experimental estimate"
    var votes = [SpinVote?]()
    if let result, let models {
      votes = RotationFit.votes(
        tracker.best.compactMap { patches[$0.time] }, launch: result, setup: calibration,
        ranker: models.optical)
    }
    let spin = AutomaticSpin.resolve(
      launch: result, foam: calibration.foam, windows: votes, models: models)
    var projection: RegulationProjection?
    if let foam = calibration.foam, let result {
      projection = FoamModel.current?.project(foam, launch: result, spin: spin)
    }
    return Analysis(
      times: times, track: tracker.best, launch: result, status: reason, spin: spin,
      regulationProjection: projection)
  }
}
