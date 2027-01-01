import CryptoKit
import Foundation
import simd

/// Native, target-right Lead 1× only. A field build carries a pinned ball
/// classifier, with no learned launch, club, spin or impact heads from the study.
enum LeadPlayTracker {
  #if DIMPLE_PLAY_RUST
    static let linked = true
    static let digest = "b12189ab7c8191aa38b4f4d11c8e0ab5835e3d92e692f6ea0d74cd466ced73bb"

    private static let weights: Data? = {
      guard let url = Bundle.main.url(forResource: "LeadPlayTracker", withExtension: "json"),
        let data = try? Data(contentsOf: url), !data.isEmpty, data.count < 65536,
        SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() == digest
      else { return nil }
      return data
    }()

    static var ready: Bool { weights != nil }
  #else
    static let linked = false
    static let digest = ""
    static let ready = true
  #endif

  static func observe(_ planes: [Data], times: [Double], limited: Bool,
    in space: SwingSpace, readout: Double) -> [SwingObservation]? {
    #if DIMPLE_PLAY_RUST
      let area = 1920 * 1080
      guard let weights, (7...37).contains(times.count), planes.count == times.count,
        planes.allSatisfy({ $0.count == area }), let trigger = times.firstIndex(of: 0),
        let forward = space.forward, forward.x > 0, space.up.z < 0,
        -simd_dot(simd_cross(space.up, forward), space.rest) > 0,
        (0.2..<12).contains(space.rest.z), abs(space.fy / space.fx - 1) <= 0.025,
        abs(space.cx - 479.5) <= 48, abs(space.cy - 269.5) <= 27
      else { return nil }
      let fx = 2 * space.fx, fy = 2 * space.fy
      let x = 2 * space.cx + 0.5 + fx * space.rest.x / space.rest.z
      let y = 2 * space.cy + 0.5 - fy * space.rest.y / space.rest.z
      let diameter = 2 * space.radius * sqrt(fx * fy) / space.rest.z

      // The Rust reader expands video range in this temporary slice. It never
      // holds a camera pointer or mutates the saved 1080p sensor planes.
      var packed = Data(capacity: area * times.count)
      for plane in planes { packed.append(plane) }
      var rows = [Double](repeating: 0, count: 5 * times.count)
      let count = weights.withUnsafeBytes { (model: UnsafeRawBufferPointer) in
        packed.withUnsafeMutableBytes { (input: UnsafeMutableRawBufferPointer) in
          times.withUnsafeBufferPointer { clock in
            rows.withUnsafeMutableBufferPointer { output in
              dimple_play_track(model.bindMemory(to: UInt8.self).baseAddress!, model.count,
                input.bindMemory(to: UInt8.self).baseAddress!, input.count, clock.baseAddress!,
                clock.count, trigger, limited ? 1 : 0, x, y, diameter, output.baseAddress!, clock.count)
            }
          }
        }
      }
      guard count >= 0, Int(count) <= times.count else { return nil }
      var result = [SwingObservation]()
      for i in 0..<Int(count) {
        let j = 5 * i, t = rows[j]
        let pixel = Pixel((rows[j + 1] - 0.5) / 2, (rows[j + 2] - 0.5) / 2)
        // Native points use frame PTS. Correct exactly once at the observed row.
        let corrected = t + readout * ((rows[j + 2] + 0.5) / 1080 - 0.5)
        let point = SwingObservation(time: corrected, pixel: pixel, confidence: rows[j + 4],
          diameter: rows[j + 3] / 2)
        guard times.contains(t), point.usable, (result.last?.time ?? -.infinity) < corrected
        else { return nil }
        result.append(point)
      }
      return result
    #else
      return nil
    #endif
  }
}
