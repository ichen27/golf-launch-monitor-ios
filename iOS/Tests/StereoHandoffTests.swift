import XCTest

@testable import SwingScope

final class StereoHandoffTests: XCTestCase {
  /// A stationary texture rendered through different intrinsics. A known crop
  /// changes both focal length and principal point. Drift is *not* in that model.
  private func frame(
    focal: Double = 300, principal: Double = 191.5,
    drift: Double = 0, brightness: Double = 0, hiddenZoom: Double = 1,
    upperOnly: Bool = false, tiled: Bool = false
  ) -> StereoFrame {
    var pixels = [UInt8]()
    for y in 0..<216 {
      for x in 0..<384 {
        let u = (Double(x) - principal - drift) * 300 / (focal * hiddenZoom)
        let v = (Double(y) - 107.5) * 300 / (focal * hiddenZoom)
        var value = 110 + 34 * sin(u * 0.63 + v * 0.13) + 29 * cos(u * 0.19 - v * 0.79)
        value += 25 * sin(0.051 * u * v / 10 + 0.023 * u * u)
        value += 15 * cos(0.003 * v * v - 0.007 * u * v)
        if tiled { value = ((x / 3 + y / 3) % 2 == 0) ? 80 : 180 }
        if upperOnly && y > 95 { value = 100 }
        pixels.append(UInt8(clamping: Int(value + brightness)))
      }
    }
    return StereoFrame(
      width: 384, height: 216, luma: pixels, fx: focal, fy: focal,
      cx: principal, cy: 107.5, pts: 2)
  }

  func testKnownCropAndExposureChange() throws {
    let check = StereoHandoff.verify(
      reference: frame(), current: frame(focal: 335, principal: 183, brightness: 24))
    XCTAssertTrue(check.accepted, "\(check)")
    XCTAssertLessThan(try XCTUnwrap(check.medianDriftPixels), 0.6)
    XCTAssertTrue(check.quadrantCounts.allSatisfy { $0 >= 3 })
    let data = try JSONEncoder().encode(check)
    XCTAssertTrue(try JSONDecoder().decode(StereoHandoffResult.self, from: data).accepted)
  }

  func testPanAndUnreportedCropAreNotFittedAway() {
    let start = frame()
    XCTAssertFalse(StereoHandoff.verify(reference: start, current: frame(drift: 6)).accepted)
    XCTAssertFalse(StereoHandoff.verify(reference: start, current: frame(hiddenZoom: 1.05)).accepted)
    XCTAssertFalse(StereoHandoff.verify(
      reference: start, current: frame(drift: 2), maxDriftPixels: 1).accepted)
    XCTAssertTrue(StereoHandoff.verify(
      reference: start, current: frame(drift: 1), maxDriftPixels: 2).accepted)
  }

  func testPoorCoverageAndRepeatedPatternCannotVerifyMount() {
    for image in [frame(upperOnly: true), frame(tiled: true)] {
      XCTAssertFalse(StereoHandoff.verify(reference: image, current: image).accepted)
    }
  }

  func testMalformedBuffersAndLimitsRejectSafely() {
    let image = frame()
    let truncated = StereoFrame(
      width: 384, height: 216, luma: [0], fx: 300, fy: 300,
      cx: 191.5, cy: 107.5, pts: 1)
    XCTAssertFalse(StereoHandoff.verify(reference: image, current: truncated).accepted)
    XCTAssertFalse(StereoHandoff.verify(reference: truncated, current: image).accepted)
    XCTAssertFalse(StereoHandoff.verify(
      reference: image, current: image, maxDriftPixels: .nan).accepted)
  }

  func testMissingHighSpeedIntrinsicsOnUnchangedMain() {
    // The setup camera supplied intrinsics. The recording format supplied only
    // a nominal field of view, corresponding to a roughly 1% shorter focal length.
    let w = 1920, h = 1080
    var state: UInt32 = 42
    var pixels = [UInt8](repeating: 0, count: w * h)
    for index in pixels.indices {
      state = 1664525 &* state &+ 1013904223
      pixels[index] = UInt8(state >> 24)
    }
    var image = pixels
    for y in 1..<(h - 1) {
      for x in 1..<(w - 1) {
        let i = y * w + x
        let v = Int(pixels[i-1]) + Int(pixels[i+1]) + Int(pixels[i-w]) + Int(pixels[i+w])
        image[i] = UInt8((v + 2 * Int(pixels[i])) / 6)
      }
    }
    let ref = StereoFrame(width: w, height: h, luma: image, fx: 1369, fy: 1369,
      cx: 960.6, cy: 541.3, pts: 1)
    func high(_ data: [UInt8], focal: Double = 1355) -> StereoFrame {
      StereoFrame(width: w, height: h, luma: data, fx: focal, fy: focal, cx: 960, cy: 540, pts: 2)
    }
    func matches(_ current: StereoFrame, measured: Bool = false, stable: Bool = true) -> Bool {
      StereoHandoff.mainView(reference: ref, current: current, measured: measured, stable: stable).accepted
    }
    XCTAssertTrue(matches(high(image)))
    XCTAssertFalse(matches(high(image), measured: true))
    XCTAssertFalse(matches(high(image), stable: false))
    XCTAssertFalse(matches(high(image, focal: 1100)))
    let shifted = Array(image.dropFirst(3)) + [0, 0, 0]
    XCTAssertFalse(matches(high(shifted)))
    // A real magnification change must remain visible, even if the nominal
    // field-of-view model would appear to explain it.
    var zoom = image
    for y in 0..<h {
      for x in 0..<w {
        let u = min(w-1, max(0, Int((Double(x - 960) * 1.011 + 960).rounded())))
        let v = min(h-1, max(0, Int((Double(y - 540) * 1.011 + 540).rounded())))
        zoom[y * w + x] = image[v * w + u]
      }
    }
    XCTAssertFalse(matches(high(zoom)))
  }
}
