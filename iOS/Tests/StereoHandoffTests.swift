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
}
