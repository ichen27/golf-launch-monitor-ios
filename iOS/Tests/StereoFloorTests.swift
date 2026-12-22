import XCTest
import simd

@testable import SwingScope

final class StereoFloorTests: XCTestCase {
  /// Render a textured horizontal plane directly into two different pinhole
  /// cameras. No point correspondences or reference heights reach the fit.
  private func scene(_ height: Double, time: Double, seed: UInt32 = 123,
    clear: Bool = false, step: Double = 0, nearLevel: Bool = false) -> StereoPair {
    render(height, time: time, seed: seed, clear: clear, step: step, nearLevel: nearLevel)[0]
  }

  // For the 1080p regression, render the texture once and add independent
  // bounded noise to each camera in three successive pairs at the same mount.
  private func render(_ height: Double, time: Double, seed: UInt32, clear: Bool = false,
    step: Double = 0, nearLevel: Bool = false, noisyHD: Bool = false,
    pitchDegrees: Double = 43, clutter: Bool = false, landscape: Bool = false,
    lateralDistortion: Double = 0, fullFloor: Bool = false,
    xScaleError: Double = 0, crosswiseStep: Bool = false) -> [StereoPair] {
    let w = noisyHD ? 1920 : 960, h = noisyHD ? 1080 : 540
    let ratio = Double(w) / 960
    let pitch = pitchDegrees * Double.pi / 180
    var down = nearLevel ? simd_normalize(SIMD3<Double>(1, 0, 0.04)) : SIMD3<Double>(0.8, 0, 0.6)
    if noisyHD { down = SIMD3(cos(pitch), 0, sin(pitch)) }
    if landscape { down = SIMD3(0, cos(pitch), sin(pitch)) }
    let t = SIMD3<Double>(0.0175, -0.0002, 0.0001)
    var state = seed
    var noise = [UInt8](repeating: 0, count: w * h)
    func byte() -> Int {
      state = state &* 1664525 &+ 1013904223
      return Int(state >> 24)
    }
    for i in noise.indices { noise[i] = UInt8(byte()) }
    var ultra = [UInt8](repeating: 105, count: w * h)
    var main = ultra
    if !clear {
      // Smooth only the Ultra region covering Main’s visible floor in HD.
      let xs = noisyHD ? (landscape ? 430..<1500 : 925..<1470) : 1..<(w - 1)
      let ys = noisyHD ? 220..<860 : 1..<(h - 1)
      for _ in 0..<(noisyHD ? 12 : 1) {
        for y in ys {
          for x in xs {
            let i = y * w + x
            let sum = Int(noise[i - 1]) + Int(noise[i + 1]) + Int(noise[i - w]) + Int(noise[i + w])
            ultra[i] = UInt8((sum + 3 * Int(noise[i])) / 7)
          }
        }
        noise = ultra
      }
      // Shallow side views have no usable texture above the horizon.
      let startY = landscape && !fullFloor && pitchDegrees < 45 ? h / 2 : 0
      for y in startY..<h {
        for x in (landscape ? 0 : w / 2)..<w {
          let a = SIMD3<Double>((Double(x) / ratio - 480) / 684, (Double(y) / ratio - 270) / 685, 1)
          let otherSide = crosswiseStep ? y < h * 2 / 3 : (landscape ? x < w / 2 : y < h / 2)
          var floor = height + (otherSide ? step : 0)
          if clutter {
            // A narrow upright face to the right, a thin strip on the
            // surface and a chair leg on the left. Only the renderer
            // sees these positions. No object mask goes to the solver.
            let slope = simd_dot(a, down)
            if (0.67...0.79).contains(Double(x) / Double(w)),
              (0.07...0.15).contains(Double(y) / Double(h)) {
              floor = min(height, (height - 0.25) * slope / (0.34 * down.x + down.z))
            }
            if (0.77...0.79).contains(Double(x) / Double(w)),
              (0.2...0.45).contains(Double(y) / Double(h)) { floor -= 0.01 }
            if x < 3 * w / 5, (0.87...0.91).contains(Double(y) / Double(h)) {
              floor = min(height, 2.4 * slope)
            }
          }
          let point = a * (floor / simd_dot(a, down)) + t
          let u = point.x / point.z, v = point.y / point.z
          let scale = 0.985 - 0.018 * (u * u + v * v)
          let px = ratio * (359 * u * (scale + xScaleError) + 480 - 0.65) - 0.5 + lateralDistortion * u * v
          let py = ratio * (360 * v * scale + 270 - 0.35) - 0.5
          let dx = px - Double(Int(px)), dy = py - Double(Int(py))
          let k = Int(py) * w + Int(px)
          func row(_ j: Int) -> Double {
            Double(ultra[j]) * (1 - dx) + Double(ultra[j + 1]) * dx
          }
          main[y * w + x] = UInt8((row(k) * (1 - dy) + row(k + w) * dy).rounded())
        }
      }
    }
    func capture(_ pixels: [UInt8]) -> [UInt8] {
      guard noisyHD else { return pixels }
      var result = pixels
      for i in pixels.indices {
        result[i] = UInt8(clamping: Int(pixels[i]) + (byte() - 128) * 12 / 128)
      }
      return result
    }
    let cx = 480 * ratio, cy = 270 * ratio
    return (0..<(noisyHD ? 3 : 1)).map { frame in
      let pts = time + Double(frame)
      return StereoPair(
        main: StereoFrame(width: w, height: h, luma: capture(main),
          fx: 684 * ratio, fy: 685 * ratio, cx: cx, cy: cy, pts: pts),
        ultra: StereoFrame(width: w, height: h, luma: capture(ultra),
          fx: 359 * ratio, fy: 360 * ratio, cx: cx - 0.5, cy: cy - 0.5, pts: pts + 0.004),
        rotation: matrix_identity_double3x3, translation: t, up: -down)
    }
  }

  func testNoisyLandscapeTrailAndLeadPlanes() throws {
    for (pitch, height) in [(14.0, 0.72), (52.38, 0.46), (60.0, 1.85)] {
      let pairs = render(height, time: 1, seed: 234, noisyHD: true,
        pitchDegrees: pitch, landscape: true)
      let comparison = StereoFloor.compare(pairs)
      let result = comparison.floor
      XCTAssertNotNil(comparison.sparse)
      XCTAssertTrue(result.accepted, "Pitch \(pitch): \(result)")
      XCTAssertEqual(try XCTUnwrap(result.heightMeters), height, accuracy: 0.05)
    }
  }

  func testShallowTrailSpansDepthAndStillDetectsAStep() throws {
    // A small, unmodeled cross term gives opposite horizontal errors
    // on the two sides. This is a stress case, not a measured lens model.
    let flat = StereoFloor.estimate(render(0.66, time: 1, seed: 431, noisyHD: true,
      pitchDegrees: 23.6, landscape: true, lateralDistortion: 2.2, fullFloor: true))
    XCTAssertTrue(flat.accepted, flat.reason)
    XCTAssertEqual(try XCTUnwrap(flat.heightMeters), 0.66, accuracy: 0.02)
    let step = StereoFloor.estimate(render(0.66, time: 1, seed: 431, step: 0.04,
      noisyHD: true, pitchDegrees: 23.6, landscape: true, fullFloor: true))
    XCTAssertFalse(step.accepted)
    XCTAssertNil(step.heightMeters)
  }

  func testTrailFitsUnequalImageScalesAndRejectsDepthDiscontinuities() throws {
    let flat = StereoFloor.estimate(render(0.82, time: 1, seed: 431, noisyHD: true,
      pitchDegrees: 31.6, landscape: true, fullFloor: true, xScaleError: 0.0025))
    XCTAssertTrue(flat.accepted, flat.reason)
    XCTAssertEqual(try XCTUnwrap(flat.heightMeters), 0.82, accuracy: 0.02)
    let fit = try XCTUnwrap(flat.fits?.first)
    XCTAssertEqual(try XCTUnwrap(fit.horizontalScaleCorrection), 0.0025, accuracy: 0.001)
    XCTAssertNotNil(fit.rowJumpPixels)
    XCTAssertNotNil(fit.columnJumpPixels)
    for crosswise in [true, false] {
      let step = StereoFloor.estimate(render(0.82, time: 1, seed: 431, step: 0.075, noisyHD: true,
        pitchDegrees: 31.6, landscape: true, fullFloor: true, crosswiseStep: crosswise))
      XCTAssertFalse(step.accepted)
      XCTAssertNil(step.heightMeters)
    }
  }

  func testRejectsIncorrectLandscapeOrientationAndTilt() {
    let pairs = [1.0, 2.0].map { render(0.84, time: $0, seed: 234, pitchDegrees: 60, landscape: true)[0] }
    for up in [SIMD3<Double>(0, 0.5, -sqrt(0.75)), SIMD3(0, -0.1, -sqrt(0.99)),
      SIMD3(0.05, -sqrt(0.2475), -sqrt(0.75)), SIMD3(0.8, 0, -0.6)] {
      let invalid = pairs.map { StereoPair(main: $0.main, ultra: $0.ultra, rotation: $0.rotation,
        translation: $0.translation, up: up) }
      let result = StereoFloor.estimate(invalid)
      XCTAssertFalse(result.accepted)
      XCTAssertNil(result.heightMeters)
      XCTAssertNil(result.fits)
    }
  }

  func testRejectsTwoLandscapeLevelsAndOutOfRangeHeight() {
    for (pitch, height, step) in [(17.0, 0.84, 0.4), (60.0, 0.41, 0.0), (14.0, 2.0, 0.0)] {
      let pairs = [1.0, 2.0].map { render(height, time: $0, seed: 234, step: step,
        pitchDegrees: pitch, landscape: true)[0] }
      let result = StereoFloor.estimate(pairs)
      XCTAssertFalse(result.accepted, "\(result)")
      XCTAssertNil(result.heightMeters)
    }
  }

  func testNoisyHDPlaneWithIndependentFrameNoise() throws {
    let pairs = render(0.87, time: 1, seed: 234, noisyHD: true)
    let comparison = StereoFloor.compare(pairs)
    let sparse = try XCTUnwrap(comparison.sparse)
    let result = comparison.floor
    XCTAssertFalse(sparse.accepted, "\(sparse)")
    XCTAssertEqual(sparse.pairsUsed, 3)
    XCTAssertTrue(result.accepted, "\(result)")
    XCTAssertEqual(result.pairsUsed, 3)
    XCTAssertGreaterThan(result.matches, sparse.matches)
    let fits = try XCTUnwrap(result.fits)
    XCTAssertEqual(fits.count, 3)
    for fit in fits {
      XCTAssertEqual(fit.regionCounts.reduce(0, +), fit.count)
      XCTAssertEqual(fit.heldOutBiasPixels.count, 4)
      XCTAssertEqual(fit.omittedHeights.count, 4)
      XCTAssertGreaterThan(fit.heightLeverage, 0)
    }
    XCTAssertNoThrow(try JSONEncoder().encode(comparison.floor))
    XCTAssertLessThan(try XCTUnwrap(result.pairSpreadMeters), try XCTUnwrap(sparse.pairSpreadMeters))
    XCTAssertEqual(try XCTUnwrap(result.heightMeters), 0.87, accuracy: 0.03)
  }

  func testSmallObjectsDoNotDefineFloorHeight() throws {
    let clear = StereoFloor.estimate(render(0.87, time: 1, seed: 431, noisyHD: true, pitchDegrees: 12))
    let clutter = StereoFloor.estimate(render(0.87, time: 1, seed: 431,
      noisyHD: true, pitchDegrees: 12, clutter: true))
    XCTAssertTrue(clear.accepted)
    XCTAssertTrue(clutter.accepted)
    let height = try XCTUnwrap(clutter.heightMeters)
    XCTAssertEqual(height, 0.87, accuracy: 0.03)
    XCTAssertEqual(height, try XCTUnwrap(clear.heightMeters), accuracy: 0.01)
  }

  func testNoisyHDSceneWithTwoFloorLevelsStillRejects() {
    let pairs = render(0.87, time: 1, seed: 234, step: 0.22, noisyHD: true)
    let result = StereoFloor.estimate(pairs)
    XCTAssertFalse(result.accepted, "\(result)")
    XCTAssertNil(result.heightMeters)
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
