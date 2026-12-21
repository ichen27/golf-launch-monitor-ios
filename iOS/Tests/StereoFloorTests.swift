import XCTest
import simd

@testable import SwingScope

final class StereoFloorTests: XCTestCase {
  /// Render a textured horizontal plane directly into two different pinhole
  /// cameras. No point correspondences or reference heights reach the fit.
  private func scene(_ height: Double, time: Double, seed: UInt32 = 123,
    clear: Bool = false, step: Double = 0, nearLevel: Bool = false) -> StereoPair {
    let w = 960, h = 540
    let down = nearLevel ? simd_normalize(SIMD3<Double>(1, 0, 0.04)) : SIMD3<Double>(0.8, 0, 0.6)
    let t = SIMD3<Double>(0.0175, -0.0002, 0.0001)
    var state = seed
    var noise = [UInt8](repeating: 0, count: w * h)
    for i in noise.indices {
      state = state &* 1664525 &+ 1013904223
      noise[i] = UInt8(state >> 24)
    }
    var ultra = [UInt8](repeating: 105, count: w * h)
    var main = ultra
    if !clear {
      for i in (w + 1)..<(noise.count - w - 1) {
        let sum = Int(noise[i - 1]) + Int(noise[i + 1]) + Int(noise[i - w]) + Int(noise[i + w])
        ultra[i] = UInt8((sum + 3 * Int(noise[i])) / 7)
      }
      for y in 0..<h {
        for x in (w / 2)..<w {
          let a = SIMD3<Double>((Double(x) - 480) / 684, (Double(y) - 270) / 685, 1)
          let floor = height + (y < h / 2 ? step : 0)
          let point = a * (floor / simd_dot(a, down)) + t
          let u = point.x / point.z, v = point.y / point.z
          let scale = 0.985 - 0.018 * (u * u + v * v)
          let px = 359 * u * scale + 479.5 - 0.65
          let py = 360 * v * scale + 269.5 - 0.35
          let dx = px - Double(Int(px)), dy = py - Double(Int(py))
          let k = Int(py) * w + Int(px)
          func row(_ j: Int) -> Double {
            Double(ultra[j]) * (1 - dx) + Double(ultra[j + 1]) * dx
          }
          main[y * w + x] = UInt8((row(k) * (1 - dy) + row(k + w) * dy).rounded())
        }
      }
    }
    return StereoPair(
      main: StereoFrame(width: w, height: h, luma: main,
        fx: 684, fy: 685, cx: 480, cy: 270, pts: time),
      ultra: StereoFrame(width: w, height: h, luma: ultra,
        fx: 359, fy: 360, cx: 479.5, cy: 269.5, pts: time + 0.004),
      rotation: matrix_identity_double3x3, translation: t, up: -down)
  }

  func testTexturedPlaneWithRelativeLensError() throws {
    let result = StereoFloor.estimate([scene(0.84, time: 1), scene(0.84, time: 2, seed: 431)])
    XCTAssertTrue(result.accepted, "\(result)")
    XCTAssertEqual(try XCTUnwrap(result.heightMeters), 0.84, accuracy: 0.04)
    XCTAssertEqual(result.pairsUsed, 2)
    XCTAssertNoThrow(try JSONEncoder().encode(result))
  }

  func testRejectsMissingOrUntexturedPairs() throws {
    let a = scene(1, time: 1, clear: true)
    XCTAssertNil(StereoFloor.estimate([]).heightMeters)
    XCTAssertNil(StereoFloor.estimate([a, a]).heightMeters)
    let blank = StereoFloor.estimate([a, scene(1, time: 2, clear: true)])
    XCTAssertFalse(blank.accepted)
    XCTAssertNil(blank.heightMeters)
    XCTAssertNoThrow(try JSONEncoder().encode(blank))
  }

  func testRejectsDisagreeingHeights() {
    let result = StereoFloor.estimate([scene(0.73, time: 1), scene(1.15, time: 2)])
    XCTAssertFalse(result.accepted, "\(result)")
    XCTAssertNil(result.heightMeters)
  }

  func testRejectsTwoDifferentLevels() {
    let result = StereoFloor.estimate([
      scene(0.70, time: 1, step: 0.35), scene(0.70, time: 2, seed: 724, step: 0.35),
    ])
    XCTAssertFalse(result.accepted, "\(result)")
    XCTAssertNil(result.heightMeters)
  }

  func testNearLevelBehindUsesLowerPortraitRegion() throws {
    let result = StereoFloor.estimate([
      scene(1.02, time: 1, nearLevel: true), scene(1.02, time: 2, seed: 234, nearLevel: true),
    ])
    XCTAssertTrue(result.accepted, "\(result)")
    XCTAssertEqual(try XCTUnwrap(result.heightMeters), 1.02, accuracy: 0.06)
  }

  func testInvalidInputsInvalidateAnOtherwiseUsableSequence() {
    let valid = [scene(0.84, time: 1), scene(0.84, time: 2)]
    let next = scene(0.84, time: 3, clear: true)
    let malformed = StereoFrame(width: 960, height: 540, luma: [0], fx: 359, fy: 360,
      cx: 479.5, cy: 269.5, pts: 3)
    for bad in [
      StereoPair(main: next.main, ultra: malformed, rotation: next.rotation,
        translation: next.translation, up: next.up),
      StereoPair(main: next.main, ultra: valid[1].ultra, rotation: next.rotation,
        translation: next.translation, up: next.up),
      StereoPair(main: next.main, ultra: next.ultra, rotation: next.rotation,
        translation: .zero, up: next.up),
      StereoPair(main: next.main, ultra: next.ultra, rotation: next.rotation,
        translation: next.translation, up: -next.up),
      StereoPair(main: next.main, ultra: next.ultra, rotation: next.rotation,
        translation: next.translation, up: SIMD3(.nan, 0, 0)),
    ] {
      let report = StereoFloor.estimate(valid + [bad])
      XCTAssertFalse(report.accepted)
      XCTAssertNil(report.heightMeters)
      XCTAssertNoThrow(try JSONEncoder().encode(report))
    }
  }
}
