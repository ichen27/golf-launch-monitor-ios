import CoreML
import Foundation

/// First-frame setup and short-burst tracking for the trail-arm portrait camera.
/// All coordinates are in one 464 × 192 grayscale crop, including the reference.
final class PortraitDetector {
  private struct Models {
    let setup, dense, precision: MLModel

    init(directory: URL) throws {
      func load(_ name: String) throws -> MLModel {
        try Assets.loadNetwork(at: directory.appendingPathComponent(name), units: .cpuOnly)
      }
      setup = try load("PortraitSetup.bin")
      dense = try load("PortraitDense.bin")
      precision = try load("PortraitPrecision.bin")
    }
  }

  private static let bundled = Result {
    let root = Bundle.main.resourceURL ?? Bundle.main.bundleURL
    return try Models(directory: root.appendingPathComponent("Portrait"))
  }
  private static let replacement = Result {
    guard let directory = Assets.rtxNativeDirectory else {
      throw Issue("No native Behind detector installed.")
    }
    return try Models(directory: directory)
  }
  private static let lock = NSLock()
  private let models: Models
  let usesRTX: Bool
  private static let area = 464 * 192

  init(rtx: Bool = false) throws {
    models = try (rtx ? Self.replacement : Self.bundled).get()
    usesRTX = rtx
  }

  private static func predict(_ model: MLModel, _ input: MLMultiArray) throws -> MLMultiArray {
    let features = try MLDictionaryFeatureProvider(dictionary: ["pixels": input])
    lock.lock()
    defer { lock.unlock() }
    let output = try model.prediction(from: features)
    guard let values = output.featureValue(for: "result")?.multiArrayValue,
      values.dataType == .float32
    else { throw Issue("Invalid portrait detector result.") }
    return values
  }

  private static func crop(
    _ frame: [UInt8], x: Int, y: Int, into input: MLMultiArray, plane: Int
  ) {
    let data = input.dataPointer.assumingMemoryBound(to: Float.self)
    // The 32 × 32 crop is centered on (floor(x) + 0.5, floor(y) + 0.5).
    for j in 0..<32 {
      let row = min(191, max(0, y + j - 15)) * 464
      for i in 0..<32 {
        data[plane * 1024 + j * 32 + i] = Float(frame[row + min(463, max(0, x + i - 15))])
      }
    }
  }

  /// Refine a nearby user mark to [x, y, diameter, confidence]. Return nil if unsure.
  func setup(_ frame: [UInt8], x: Double, y: Double) throws -> [Double]? {
    guard frame.count == Self.area else { throw Issue("Expected a 464 × 192 setup image.") }
    guard (15..<448).contains(x), (15..<176).contains(y) else { return nil }
    let patch = try MLMultiArray(shape: [1, 1, 32, 32], dataType: .float32)
    Self.crop(frame, x: Int(x), y: Int(y), into: patch, plane: 0)
    let result = try Self.predict(models.setup, patch)
    guard result.count == 4 else { throw Issue("Unexpected portrait setup output.") }
    let score = 1 / (1 + exp(-result[0].doubleValue))
    let dx = result[1].doubleValue * 4
    let dy = result[2].doubleValue * 4
    let diameter = 11 + 6 * result[3].doubleValue
    guard score >= 0.65, abs(dx) <= 8, abs(dy) <= 8, diameter > 3, diameter < 24 else {
      return nil
    }
    return [floor(x) + 0.5 + dx, floor(y) + 0.5 + dy, diameter, score]
  }

  private static func half(_ frame: [UInt8], into input: MLMultiArray, plane: Int) {
    let data = input.dataPointer.assumingMemoryBound(to: Float.self)
    for y in 0..<96 {
      for x in 0..<232 {
        let pos = 2 * (y * 464 + x)
        let top = Int(frame[pos]) + Int(frame[pos + 1])
        let bottom = Int(frame[pos + 464]) + Int(frame[pos + 465])
        data[plane * 96 * 232 + y * 232 + x] = Float((top + bottom + 2) / 4)
      }
    }
  }

  private struct Peak {
    let x, y: Int
    let probability: Double
  }

  // Same 3 × 3 maximum, cubed confidence weighting and threshold as dual_ball.BallReader.
  private static func peaks(_ heat: MLMultiArray) throws -> [Peak] {
    guard heat.shape.map(\.intValue) == [1, 4, 24, 58] else {
      throw Issue("Unexpected portrait heatmap size.")
    }
    let stride = heat.strides.map(\.intValue)
    let data = heat.dataPointer.assumingMemoryBound(to: Float.self)
    func value(_ y: Int, _ x: Int, _ k: Int) -> Double {
      Double(data[k * stride[1] + y * stride[2] + x * stride[3]])
    }
    var peaks: [Peak] = []
    for y in 0..<24 {
      column: for x in 0..<58 {
        let logit = value(y, x, 0)
        let score = 1 / (1 + exp(-logit))
        guard score >= 0.13 else { continue }
        var u = 0.0
        var v = 0.0
        var sum = 0.0
        for j in max(y - 1, 0)...min(y + 1, 23) {
          for i in max(x - 1, 0)...min(x + 1, 57) {
            let neighbor = value(j, i, 0)
            if neighbor > logit { continue column }
            let p = 1 / (1 + exp(-neighbor))
            let weight = p * p * p
            u += weight * (Double(i * 8) + 0.5 + 5 * value(j, i, 1))
            v += weight * (Double(j * 8) + 0.5 + 5 * value(j, i, 2))
            sum += weight
          }
        }
        let cx = floor(u / sum)
        let cy = floor(v / sum)
        guard (-16..<480).contains(cx), (-16..<208).contains(cy) else { continue }
        peaks.append(Peak(x: Int(cx), y: Int(cy), probability: score))
      }
    }
    return Array(peaks.sorted { $0.probability > $1.probability }.prefix(12))
  }

  /// One array per frame, each row [x, y, diameter, confidence, σx, σy, σd].
  func candidates(_ frames: [[UInt8]]) throws -> [[[Double]]] {
    guard frames.count == 16, frames.allSatisfy({ $0.count == Self.area }) else {
      throw Issue("Expected 16 grayscale portrait frames at 464 × 192.")
    }
    return try searchCandidates(frames)
  }

  // A delayed reveal can put the first outbound sample outside a 16-frame
  // burst. Reuse the same image models to propose a burst, bounded in time.
  func searchCandidates(_ frames: [[UInt8]]) throws -> [[[Double]]] {
    guard (8...128).contains(frames.count), frames.allSatisfy({ $0.count == Self.area }) else {
      throw Issue("Invalid portrait search interval.")
    }
    let pair = try MLMultiArray(shape: [1, 2, 96, 232], dataType: .float32)
    let patch = try MLMultiArray(shape: [1, 2, 32, 32], dataType: .float32)
    Self.half(frames[0], into: pair, plane: 1)
    return try frames.map { frame in
      Self.half(frame, into: pair, plane: 0)
      let heat = try Self.predict(models.dense, pair)
      return try Self.peaks(heat).map { peak in
        Self.crop(frame, x: peak.x, y: peak.y, into: patch, plane: 0)
        Self.crop(frames[0], x: peak.x, y: peak.y, into: patch, plane: 1)
        let result = try Self.predict(models.precision, patch)
        guard result.count == 6 else { throw Issue("Unexpected portrait precision output.") }
        let x = Double(peak.x) + 0.5 + result[0].doubleValue
        let y = Double(peak.y) + 0.5 + result[1].doubleValue
        let diameter = 12 + result[2].doubleValue
        let scale = (3...5).map { exp(max(-4.5, min(2, result[$0].doubleValue))) }
        return [x, y, diameter, peak.probability] + scale
      }
    }
  }
}
