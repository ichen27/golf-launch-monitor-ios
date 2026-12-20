import CoreML
import Foundation

/// Five grayscale observations before nominal contact. A detection describes
/// a visible silhouette in the upright camera, never an impact or a 3D pose.
final class PortraitClubHead {
  private let network: MLModel
  private let lock = NSLock()
  private static let width = 464

  #if !CLUB_APPROACH_REPLAY
    static let bundled = try? PortraitClubHead(
      network: Assets.loadNetwork(
        at: PortraitAnalysis.directory.appending(path: "PortraitClub.bin"), units: .cpuOnly))
  #endif

  init(network: MLModel) {
    self.network = network
  }

  func approach(frames: [[UInt8]], address: Pixel, diameter: Double) throws
    -> PortraitClubTrace.Approach?
  {
    guard frames.count == 5, let first = frames.first,
      first.count % Self.width == 0, (192...256).contains(first.count / Self.width),
      frames.allSatisfy({ $0.count == first.count }),
      (0..<464).contains(address.x), (0..<192).contains(address.y), (4...24).contains(diameter)
    else { return nil }
    let rows = first.count / Self.width
    let left = max(0, min(Int(address.x) - 176, 144))
    let top = max(0, min(Int(address.y) - 66, 80))
    let input = try MLMultiArray(shape: [1, 5, 88, 160], dataType: .float32)
    let p = input.dataPointer.assumingMemoryBound(to: Float.self)
    for (i, plane) in frames.enumerated() {
      for y in 0..<88 {
        let a = min(rows - 1, top + y * 2) * Self.width + left
        let b = min(rows - 1, top + y * 2 + 1) * Self.width + left
        for x in 0..<160 {
          let u = 2 * x
          let sum =
            Int(plane[a + u]) + Int(plane[a + u + 1])
            + Int(plane[b + u]) + Int(plane[b + u + 1])
          p[(i * 88 + y) * 160 + x] = Float((sum + 2) / 4)
        }
      }
    }
    let features = try MLDictionaryFeatureProvider(dictionary: ["pixels": input])
    lock.lock()
    defer { lock.unlock() }
    let result = try network.prediction(from: features)
    guard let maps = result.featureValue(for: "result")?.multiArrayValue else { return nil }
    return Self.decode(maps, left: left, top: top, rows: rows, address: address, diameter: diameter)
  }

  static func decode(
    _ maps: MLMultiArray, left: Int, top: Int, rows: Int, address: Pixel, diameter d: Double
  ) -> PortraitClubTrace.Approach? {
    guard maps.shape.map(\.intValue) == [1, 5, 44, 80], maps.dataType == .float32,
      (4...24).contains(d), (192...256).contains(rows),
      (0...144).contains(left), (0...80).contains(top)
    else { return nil }
    let data = maps.dataPointer.assumingMemoryBound(to: Float.self)
    let stride = maps.strides.map(\.intValue)
    var points = [Pixel]()
    for i in 0..<5 {
      func logit(_ x: Int, _ y: Int) -> Double {
        Double(data[i * stride[1] + y * stride[2] + x * stride[3]])
      }
      var peak = -Double.infinity
      var cx = 0
      var cy = 0
      for y in 0..<44 {
        for x in 0..<80 {
          let v = logit(x, y)
          guard v.isFinite else { return nil }
          if v > peak {
            peak = v
            cx = x
            cy = y
          }
        }
      }
      guard 1 / (1 + exp(-peak)) >= 0.40, (1..<79).contains(cx), (1..<43).contains(cy)
      else { return nil }
      var sx = 0.0
      var sy = 0.0
      var total = 0.0
      for y in max(0, cy - 2)...min(43, cy + 2) {
        for x in max(0, cx - 2)...min(79, cx + 2) {
          let p = 1 / (1 + exp(-logit(x, y)))
          let w = p * p
          sx += Double(x) * w
          sy += Double(y) * w
          total += w
        }
      }
      let point = Pixel(Double(left) + 0.5 + 4 * sx / total, Double(top) + 0.5 + 4 * sy / total)
      guard point.y < Double(rows) - 3, point.x < 461, point.x > 2 else { return nil }
      if let previous = points.last, point.distance(previous) > 8 * d { return nil }
      points.append(point)
    }
    guard points[4].distance(address) < 6 * d,
      points.contains(where: { $0.distance(points[4]) > 0.75 * d })
    else { return nil }
    let rms = PortraitClubTrace.fitResidual(points)
    guard rms < 0.32 * d else { return nil }
    return .init(points: points, rmsPixels: rms, detector: "PortraitClub-v1")
  }
}
