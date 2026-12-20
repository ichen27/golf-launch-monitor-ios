import Foundation
import XCTest

@testable import SwingScope

final class StrikeRotationTests: XCTestCase {
  private enum Pattern { case marked, plain, repeated, shuffled }

  /// Independent forward projection. Paint soft ink dots at known latitudes
  /// on a rotating ball. No marked-ball coordinates enter the estimator.
  private func shot(
    rpm: Double = 3600, axis: Double = 12, direction: Double = 1, fps: Double = 240,
    pattern: Pattern = .marked, count: Int = 7, focal: Double = 755
  ) -> StrikeCapture {
    typealias V = SIMD3<Double>
    let tilt = atan2(1.6, 1.0)
    let e = 18 * Double.pi / 180
    let a = axis * .pi / 180
    let pole = V(-sin(e) * sin(a), -cos(a), cos(e) * sin(a))
    let zero = V(cos(e), 0, sin(e))
    let quarter = V(-sin(e) * cos(a), sin(a), cos(e) * cos(a))
    let fov = 2 * atan(480 / focal) * 180 / .pi
    var samples = [StrikeSample]()
    var frames = [StrikeCapture.Frame]()
    for i in 0...count {
      let row = fps == 240 ? 0.003 / 540 : 0
      let nominal = max(0, (Double(i) - 0.6) / fps)
      var t = nominal
      for _ in 0..<3 {
        let rise = 39 * sin(e) * t - 4.903325 * t * t
        let depth = hypot(1.6, 1) - sin(tilt) * rise
        t = nominal - row * focal * cos(tilt) * rise / depth
      }
      let height = 39 * sin(e) * t - 4.903325 * t * t
      let x = direction * (39 * cos(e) * t - 0.4)
      let y = -cos(tilt) * height
      let z = hypot(1.6, 1) - sin(tilt) * height
      let u = 479.5 + focal * x / z
      let v = 269.5 + focal * y / z
      let r = focal * 0.021335 / z * pow(1 + (x * x + y * y) / (z * z), 0.25)
      let time = 12 + Double(i) / fps
      samples.append(StrikeSample(x: u, y: v, diameter: 2 * r, time: time))
      guard i > 0 else { continue }
      var dots = [SIMD2<Double>]()
      for k in 0..<14 where pattern != .plain {
        let m = pattern == .repeated ? k / 2 : k
        let h = (Double(m) + 0.5) / (pattern == .repeated ? 3.5 : 7) - 1
        let longitude = Double(m) * 2.41 + 0.27 * cos(Double(m) * 1.68)
        let angle =
          rpm * t * .pi / 30 + longitude
          + (pattern == .repeated && k % 2 != 0 ? .pi : 0)
          + (pattern == .shuffled ? sin(Double(i * k)) * 2 : 0)
        let normal = pole * h + (zero * cos(angle) + quarter * sin(angle)) * sqrt(1 - h * h)
        let dx = direction * normal.x
        let dy = direction * sin(tilt) * normal.y - cos(tilt) * normal.z
        let dz = -direction * cos(tilt) * normal.y - sin(tilt) * normal.z
        guard x * dx + y * dy + z * dz < -0.2 * z else { continue }
        let scale = focal / (z + 0.021335 * dz)
        let dot = SIMD2(479.5 + (x + 0.021335 * dx) * scale, 269.5 + (y + 0.021335 * dy) * scale)
        let dt = (dot.y - v) * row
        let rise = (39 * sin(e) - 9.80665 * t) * dt
        let q = focal / (z - sin(tilt) * rise + 0.021335 * dz)
        dots.append(
          SIMD2(
            479.5 + (x + direction * 39 * cos(e) * dt + 0.021335 * dx) * q,
            269.5 + (y - cos(tilt) * rise + 0.021335 * dy) * q))
      }
      var image = Data(repeating: 70, count: 960 * 540)
      let side = Int(ceil(r))
      for row in (Int(v) - side)...(Int(v) + side) where (0..<540).contains(row) {
        for col in (Int(u) - side)...(Int(u) + side) where (0..<960).contains(col) {
          guard hypot(Double(col) - u, Double(row) - v) < r else { continue }
          var value = 220.0
          for p in dots {
            let d = p - SIMD2(Double(col), Double(row))
            value -= 145 * exp(-(d * d).sum() / 1.5)
          }
          image[row * 960 + col] = UInt8(max(0, value))
        }
      }
      frames.append(.init(time: time, pixels: image))
    }
    return StrikeCapture(
      frames: frames, samples: samples, width: 960, height: 540, fov: fov,
      tilt: tilt * 180 / .pi, roll: 0, direction: direction)
  }

  func testVisibleInkSupportsSignedSpinOnBothSides() throws {
    for (direction, rpm, axis) in [(1.0, 3600.0, 12.0), (-1.0, 2730.0, -10.0)] {
      let burst = shot(rpm: rpm, axis: axis, direction: direction)
      let launch = try XCTUnwrap(burst.launch)
      let fit = try XCTUnwrap(StrikeRotation.measure(burst, launch: launch))
      XCTAssertEqual(fit.rpm, rpm, accuracy: 100)
      XCTAssertEqual(fit.axisDeg, axis, accuracy: 3)
    }
  }

  func testAmbiguousOrInsufficientRotationAbstains() throws {
    let launch = try XCTUnwrap(shot().launch)
    for burst in [
      shot(pattern: .plain), shot(pattern: .repeated), shot(pattern: .shuffled),
      shot(rpm: 0), shot(rpm: 7200), shot(rpm: 8250, axis: -2, pattern: .repeated), shot(fps: 120),
      shot(count: 3), shot(focal: 390),
    ] {
      XCTAssertNil(StrikeRotation.measure(burst, launch: launch))
    }
  }

  func testOptionalGateCanOnlyRecoverASupportedPeak() throws {
    func fixedConfidence(_ p: Float) -> StrikeNetwork {
      StrikeNetwork(
        version: 1, inputs: 13, side: 0, outputs: 1,
        layers: [
          .init(
            op: "dense", weights: [Float](repeating: 0, count: 13), bias: [p],
            kernel: nil, stride: nil, pad: nil)
        ])
    }
    let marked = shot(rpm: 4950, axis: -2)
    let launch = try XCTUnwrap(marked.launch)
    XCTAssertNil(StrikeRotation.measure(marked, launch: launch, network: nil))
    XCTAssertNil(StrikeRotation.measure(marked, launch: launch, network: fixedConfidence(0.74)))
    let recovered = try XCTUnwrap(
      StrikeRotation.measure(marked, launch: launch, network: fixedConfidence(0.99)))
    XCTAssertEqual(recovered.rpm, 4950, accuracy: 100)
    XCTAssertEqual(recovered.axisDeg, -2, accuracy: 3)

    // A low network score cannot suppress an original high-confidence read.
    XCTAssertNotNil(StrikeRotation.measure(shot(), launch: launch, network: fixedConfidence(0)))
    for burst in [
      shot(pattern: .plain), shot(pattern: .shuffled),
      shot(rpm: 8250, axis: -2, pattern: .repeated),
      shot(rpm: 0), shot(fps: 120), shot(count: 3),
    ] {
      XCTAssertNil(StrikeRotation.measure(burst, launch: launch, network: fixedConfidence(1)))
    }
  }
}
