import CoreML
import Foundation

/// One instance per serial camera worker. Coordinates are pixels of the 192px RGB zone.
final class RTXBallDetector {
  struct Ball {
    let x, y, diameter, confidence: Double
    /// PrecisionNet's predicted error scales for x, y and diameter, in pixels.
    let uncertainty: SIMD3<Double>?
  }

  private static let side = 192
  private static let bytes = side * side * 3
  private let stationary, color, dense, precision: MLModel

  init(directory: URL, view: String) throws {
    guard ["behind", "trail", "lead"].contains(view) else {
      throw Issue("Unknown ball detector position.")
    }
    let folder = directory.appendingPathComponent("ball").appendingPathComponent(view)
    func load(_ name: String) throws -> MLModel {
      try Assets.loadNetwork(at: folder.appendingPathComponent(name + ".bin"), units: .cpuOnly)
    }
    stationary = try load("Setup")
    color = try load("BallNet")
    dense = try load("DenseBall")
    precision = try load("PrecisionNet")
  }

  private func predict(_ model: MLModel, _ pixels: MLMultiArray) throws -> MLMultiArray {
    let features = try MLDictionaryFeatureProvider(dictionary: ["pixels": pixels])
    let result = try model.prediction(from: features)
    guard let output = result.featureValue(for: "result")?.multiArrayValue,
      output.dataType == .float32
    else { throw Issue("Invalid camera network output.") }
    return output
  }

  private static func probability(_ logit: Double) -> Double {
    1 / (1 + exp(-logit))
  }

  // Match the half-pixel patch center and edge replication used by trajectory_detail.crop.
  private static func crop(
    _ rgb: [UInt8], x: Int, y: Int, into patch: MLMultiArray, plane: Int, gray: Bool = false
  ) {
    let out = patch.dataPointer.assumingMemoryBound(to: Float.self)
    for j in 0..<32 {
      let row = min(side - 1, max(0, y + j - 15)) * side
      for i in 0..<32 {
        let k = 3 * (row + min(side - 1, max(0, x + i - 15)))
        let index = plane * 1024 + j * 32 + i
        if gray {
          // OpenCV RGB2GRAY's integer coefficients and rounding.
          let luma = Int(rgb[k]) * 9798 + Int(rgb[k + 1]) * 19235 + Int(rgb[k + 2]) * 3735
          out[index] = Float((luma + 16384) >> 15)
        } else {
          out[index] = Float(rgb[k])
          out[index + 1024] = Float(rgb[k + 1])
          out[index + 2048] = Float(rgb[k + 2])
        }
      }
    }
  }

  static func address(_ result: MLMultiArray, x: Int, y: Int, gray: Bool) throws -> Ball? {
    guard result.count == 4 else { throw Issue("Invalid setup network output.") }
    let values = (0..<4).map { result[$0].doubleValue }
    guard values.allSatisfy(\.isFinite) else { return nil }
    let score = probability(values[0])
    let diameter = 11 + 6 * values[3]
    let dx = 4 * values[1]
    let dy = 4 * values[2]
    guard score >= 0.65, abs(dx) <= 8, abs(dy) <= 8, diameter > 3,
      diameter < (gray ? 24 : 26)
    else { return nil }
    return Ball(
      x: Double(x) + 0.5 + dx, y: Double(y) + 0.5 + dy, diameter: diameter,
      confidence: score, uncertainty: nil)
  }

  /// Test the monochrome address refiner first, then BallNet on the original RGB if needed.
  func setup(rgb: [UInt8], x: Double, y: Double) throws -> Ball? {
    guard rgb.count == Self.bytes else { throw Issue("Invalid camera setup image.") }
    guard (15..<176).contains(x), (15..<176).contains(y) else { return nil }
    let u = Int(x)
    let v = Int(y)
    for gray in [true, false] {
      let planes: NSNumber = gray ? 1 : 3
      let patch = try MLMultiArray(shape: [1, planes, 32, 32], dataType: .float32)
      Self.crop(rgb, x: u, y: v, into: patch, plane: 0, gray: gray)
      let result = try predict(gray ? stationary : color, patch)
      if let ball = try Self.address(result, x: u, y: v, gray: gray) { return ball }
    }
    return nil
  }

  static func half(_ rgb: [UInt8], into input: MLMultiArray, plane: Int) {
    let out = input.dataPointer.assumingMemoryBound(to: Float.self)
    let width = side / 2
    let pitch = side * 3
    for y in 0..<width {
      for x in 0..<width {
        let base = y * 2 * pitch + x * 6
        for c in 0..<3 {
          let k = base + c
          let a = Int(rgb[k]) + Int(rgb[k + 3])
          let b = Int(rgb[k + pitch]) + Int(rgb[k + pitch + 3])
          out[(plane + c) * width * width + y * width + x] = Float((a + b + 2) / 4)
        }
      }
    }
  }

  // The RTX evaluation retains only the leading local maximum at confidence >= 0.50.
  // Its center is refined with cubed probability weights over the neighboring cells.
  static func peak(_ heat: MLMultiArray) throws -> (x: Int, y: Int, score: Double)? {
    guard heat.dataType == .float32, heat.shape.map(\.intValue) == [1, 4, 24, 24] else {
      throw Issue("Invalid camera detection grid.")
    }
    let strides = heat.strides.map(\.intValue)
    let data = heat.dataPointer.assumingMemoryBound(to: Float.self)
    func value(_ y: Int, _ x: Int, _ c: Int) -> Double {
      Double(data[c * strides[1] + y * strides[2] + x * strides[3]])
    }
    var best = -Double.infinity
    var u = 0
    var v = 0
    for y in 0..<24 {
      for x in 0..<24 {
        let logit = value(y, x, 0)
        if logit > best {
          best = logit
          u = x
          v = y
        }
      }
    }
    guard best >= 0, best.isFinite else { return nil }
    var total = 0.0
    var cx = 0.0
    var cy = 0.0
    for j in max(0, v - 1)...min(23, v + 1) {
      for i in max(0, u - 1)...min(23, u + 1) {
        let p = probability(value(j, i, 0))
        let w = p * p * p
        cx += w * (Double(i * 8) + 0.5 + 5 * value(j, i, 1))
        cy += w * (Double(j * 8) + 0.5 + 5 * value(j, i, 2))
        total += w
      }
    }
    let x = floor(cx / total)
    let y = floor(cy / total)
    guard (-16..<208).contains(x), (-16..<208).contains(y) else { return nil }
    return (Int(x), Int(y), probability(best))
  }

  /// Return one optional estimate per frame. Never replace missing frames with repeated centers.
  func track(reference: [UInt8], frames: [[UInt8]]) throws -> [Ball?] {
    guard reference.count == Self.bytes, (1...128).contains(frames.count),
      frames.allSatisfy({ $0.count == Self.bytes })
    else { throw Issue("Invalid camera tracking burst.") }
    let pair = try MLMultiArray(shape: [1, 6, 96, 96], dataType: .float32)
    let patch = try MLMultiArray(shape: [1, 6, 32, 32], dataType: .float32)
    Self.half(reference, into: pair, plane: 3)
    return try frames.map { frame -> Ball? in
      Self.half(frame, into: pair, plane: 0)
      guard let peak = try Self.peak(predict(dense, pair)) else { return nil }
      Self.crop(frame, x: peak.x, y: peak.y, into: patch, plane: 0)
      Self.crop(reference, x: peak.x, y: peak.y, into: patch, plane: 3)
      let result = try predict(precision, patch)
      guard result.count == 6 else { throw Issue("Invalid camera refinement output.") }
      let values = (0..<6).map { result[$0].doubleValue }
      guard values.allSatisfy(\.isFinite) else { return nil }
      let x = Double(peak.x) + 0.5 + values[0]
      let y = Double(peak.y) + 0.5 + values[1]
      let diameter = 12 + values[2]
      guard (0..<192).contains(x), (0..<192).contains(y), diameter > 0, diameter < 192 else {
        return nil
      }
      let sigma = values[3...].map { exp(max(-4.5, min(2, $0))) }
      return Ball(
        x: x, y: y, diameter: diameter, confidence: peak.score,
        uncertainty: SIMD3(sigma[0], sigma[1], sigma[2]))
    }
  }
}
