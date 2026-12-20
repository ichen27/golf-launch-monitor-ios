import CoreML
import Foundation

/// Shared feature extractor for all three camera positions. Each independent
/// heatmap returns (x, y, confidence) in the original 192 × 192 pixel zone.
final class RTXJointEncoder {
  typealias Estimate = (ball: SIMD3<Double>?, club: SIMD3<Double>?)
  private let model: MLModel

  init(directory: URL) throws {
    model = try Assets.loadNetwork(
      at: directory.appendingPathComponent("joint.bin"), units: .cpuOnly)
  }

  static func decode(_ heat: MLMultiArray) throws -> Estimate {
    guard heat.dataType == .float32, heat.shape.map(\.intValue) == [1, 6, 24, 24] else {
      throw Issue("Invalid joint ball and club output.")
    }
    let stride = heat.strides.map(\.intValue)
    let data = heat.dataPointer.assumingMemoryBound(to: Float.self)
    func decodeHead(_ channel: Int) -> SIMD3<Double>? {
      let start = channel * stride[1]
      var maximum = -Float.infinity
      var u = 0
      var v = 0
      for row in 0..<24 {
        for col in 0..<24 {
          let value = data[start + row * stride[2] + col * stride[3]]
          if value > maximum {
            maximum = value
            u = col
            v = row
          }
        }
      }
      guard maximum.isFinite, maximum >= 0 else { return nil }
      let cell = start + v * stride[2] + u * stride[3]
      let x = Double(u * 8) + 3.5 + 8 * Double(data[cell + stride[1]])
      let y = Double(v * 8) + 3.5 + 8 * Double(data[cell + 2 * stride[1]])
      guard (0...191).contains(x), (0...191).contains(y) else { return nil }
      return SIMD3(x, y, 1 / (1 + exp(-Double(maximum))))
    }
    return (decodeHead(0), decodeHead(3))
  }

  func track(reference: [UInt8], frames: [[UInt8]]) throws -> [Estimate] {
    let bytes = 192 * 192 * 3
    guard reference.count == bytes, (1...128).contains(frames.count),
      frames.allSatisfy({ $0.count == bytes })
    else {
      throw Issue("Invalid joint tracking burst.")
    }
    let pair = try MLMultiArray(shape: [1, 6, 96, 96], dataType: .float32)
    RTXBallDetector.half(reference, into: pair, plane: 3)
    return try frames.map { frame in
      RTXBallDetector.half(frame, into: pair, plane: 0)
      let inputs = try MLDictionaryFeatureProvider(dictionary: ["pixels": pair])
      let output = try model.prediction(from: inputs)
      guard let heat = output.featureValue(for: "result")?.multiArrayValue else {
        throw Issue("Missing ball and club heatmaps.")
      }
      return try Self.decode(heat)
    }
  }
}
