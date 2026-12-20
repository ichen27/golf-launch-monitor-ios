import CoreML
import CoreVideo
import Foundation

// Automatic recordings end 220 ms after the departure trigger. Keep the same
// reference and post-impact window used in the 240 fps phone replay tests.
struct TrajectoryWindow {
  let start: Double
  let end: Double

  init?(duration: Double, fps: Float) {
    guard (230...250).contains(fps), duration.isFinite, duration >= 64 / Double(fps) else {
      return nil
    }
    let rate = Double(fps)
    start = duration - 64.5 / rate
    end = duration - 31.5 / rate
  }

  func contains(_ time: Double) -> Bool { time >= start && time < end }
}

final class TrajectoryDetector {
  private struct Models {
    let dense: MLModel
    let detail: MLModel

    init(directory: URL? = nil) throws {
      func load(_ name: String) throws -> MLModel {
        let path = directory?.appendingPathComponent(name) ?? Assets.file(name)
        return try Assets.loadNetwork(at: path, units: .all)
      }
      dense = try load("DenseBall.bin")
      detail = try load("PrecisionNet.bin")
    }
  }

  // Keep model compilation out of the frame loop. Buffers and reference frames
  // are owned by one analysis only, even if replay and recording overlap.
  private static let models = try? Models()
  private static let replacement = Assets.rtxNativeDirectory.flatMap { try? Models(directory: $0) }
  private static let predictionLock = NSLock()
  private let models: Models
  private let pair: MLMultiArray
  private let crop: MLMultiArray
  private var reference: [UInt8]?
  private var current = [UInt8](repeating: 0, count: 960 * 540 * 4)

  init?(rtx: Bool = false) throws {
    guard let models = rtx ? Self.replacement : Self.models else { return nil }
    self.models = models
    pair = try MLMultiArray(shape: [1, 6, 270, 480], dataType: .float32)
    crop = try MLMultiArray(shape: [1, 6, 32, 32], dataType: .float32)
  }

  static func predict(_ model: MLModel, _ tensor: MLMultiArray) throws -> MLMultiArray {
    // Replay can run while a session is finishing a shot.
    predictionLock.lock()
    defer { predictionLock.unlock() }
    let output = try model.prediction(
      from: MLDictionaryFeatureProvider(dictionary: ["pair": tensor]))
    guard let result = output.featureValue(for: "result")?.multiArrayValue,
      result.dataType == .float32
    else { throw Issue("Invalid trajectory model output.") }
    return result
  }

  // Downsample 2x2 blocks at the same pixel centers as the training inputs.
  private func fill(_ image: [UInt8], offset: Int) {
    let area = 480 * 270
    let data = pair.dataPointer.assumingMemoryBound(to: Float.self)
    for y in 0..<270 {
      for x in 0..<480 {
        let src = (2 * y * 960 + 2 * x) * 4
        for k in 0..<3 {
          let j = src + 2 - k
          let top = Int(image[j]) + Int(image[j + 4])
          let bottom = Int(image[j + 3840]) + Int(image[j + 3844])
          data[(offset + k) * area + y * 480 + x] = Float((top + bottom + 2) / 4)
        }
      }
    }
  }

  struct Peak {
    let x, y, score: Double
  }

  static func peaks(_ result: MLMultiArray, study: Bool = false) throws -> [Peak] {
    // The grayscale impact pair uses a 464 × 192 crop and a lower proposal
    // threshold. Its refiner samples replicated borders, even at a partial disk.
    let height = study ? 24 : 68, width = study ? 58 : 120
    let threshold = study ? 0.13 : 0.65
    let shape = result.shape.map(\.intValue)
    guard shape == [1, 4, height, width], result.dataType == .float32 else {
      throw Issue("Unexpected DenseBall grid.")
    }
    let stride = result.strides.map(\.intValue)
    let raw = result.dataPointer.assumingMemoryBound(to: Float.self)
    func value(_ y: Int, _ x: Int, _ k: Int) -> Double {
      Double(raw[k * stride[1] + y * stride[2] + x * stride[3]])
    }
    var found = [Peak]()
    for y in 0..<height {
      column: for x in 0..<width {
        let score = 1 / (1 + exp(-value(y, x, 0)))
        guard score >= threshold else { continue }
        var u = 0.0
        var v = 0.0
        var total = 0.0
        for j in max(0, y - 1)...min(height - 1, y + 1) {
          for i in max(0, x - 1)...min(width - 1, x + 1) {
            let p = 1 / (1 + exp(-value(j, i, 0)))
            if p > score { continue column }
            let weight = p * p * p
            u += weight * (Double(i * 8) + 0.5 + 5 * value(j, i, 1))
            v += weight * (Double(j * 8) + 0.5 + 5 * value(j, i, 2))
            total += weight
          }
        }
        if study ? (abs(u / total) < 960 && abs(v / total) < 540)
          : ((0..<960).contains(u / total) && (0..<540).contains(v / total)) {
          found.append(Peak(x: u / total, y: v / total, score: score))
        }
      }
    }
    return Array(found.sorted { $0.score > $1.score }.prefix(12))
  }

  private func refine(_ peak: Peak, reference: [UInt8], time: Double, readout: Double) throws
    -> Detection?
  {
    let cx = Int(peak.x)
    let cy = Int(peak.y)
    let data = crop.dataPointer.assumingMemoryBound(to: Float.self)
    // A half-pixel center on a 32-wide OpenCV patch puts its first pixel at floor(x)-15.
    for y in 0..<32 {
      let row = min(539, max(0, cy + y - 15)) * 960
      for x in 0..<32 {
        let j = (row + min(959, max(0, cx + x - 15))) * 4
        for k in 0..<3 {
          let dst = k * 1024 + y * 32 + x
          data[dst] = Float(current[j + 2 - k])
          data[dst + 3072] = Float(reference[j + 2 - k])
        }
      }
    }
    let result = try Self.predict(models.detail, crop)
    guard result.count == 6 else { throw Issue("Unexpected PrecisionNet result.") }
    let point = Pixel(
      Double(cx) + 0.5 + result[0].doubleValue, Double(cy) + 0.5 + result[1].doubleValue)
    let diameter = 12 + result[2].doubleValue
    guard (0..<960).contains(point.x), (0..<540).contains(point.y), diameter > 3, diameter < 36
    else { return nil }
    let errors = (3...5).map { result[$0].doubleValue }
    let precision = errors.allSatisfy(\.isFinite)
      ? SIMD3<Double>(errors.map { exp(max(-4.5, min(2, $0))) }) : nil
    return Detection(
      pixel: point, diameter: diameter,
      time: time + readout * ((point.y + 0.5) / 540 - 0.5), probability: peak.score, pixelErrors: precision)
  }

  func detections(_ buffer: CVPixelBuffer, at time: Double, readout: Double) throws -> [Detection] {
    try Detector.resize(buffer, into: &current)
    if reference == nil {
      reference = current
      fill(current, offset: 3)
    }
    guard let reference else { return [] }
    fill(current, offset: 0)
    let grid = try Self.predict(models.dense, pair)
    return try Self.peaks(grid).compactMap {
      try refine($0, reference: reference, time: time, readout: readout)
    }
  }
}
