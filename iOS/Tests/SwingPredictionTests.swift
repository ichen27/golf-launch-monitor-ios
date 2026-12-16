import XCTest
@testable import SwingScope

final class SwingPredictionTests: XCTestCase {
  private let base: [Double] = [104, 19, 1, 78, 25, 2, 1, -4, -5, 3, 4500, -2]
  private let head: [Double] = [76, 50, 20, 30, 2, 8, 10]
  private let range: [Double] = [104, 19, 1, 75, 23, -1, -5, -1, -7, 6, 5100, 10]

  func testCappedMotionAndOptionalRangeReadingAreSeparate() throws {
    let r = try XCTUnwrap(SwingPrediction.combine(base: base, history: range, head: head, support: 3))
    XCTAssertEqual(r.values, [104, 19, 1, 78, 25, 2, 1, -0.25, 1, 3, 4500, -2])
    XCTAssertEqual(r.rangeEstimate, [104, 19, 1, 75, 23, 2, 1, -0.25, 1, 3, 5100, -2])
    XCTAssertEqual(base[7], -4)
  }

  func testPartialCorrectionAndHistoryMismatch() throws {
    var estimate = head
    estimate[4] = -6
    estimate[5] = -9
    let r = try XCTUnwrap(SwingPrediction.combine(base: base, history: nil, head: estimate, support: 2))
    XCTAssertEqual(r.values[7], -5.5)
    XCTAssertEqual(r.values[8], -8)
    XCTAssertNil(r.rangeEstimate)
    for i in [0, 1, 2, 3, 10] {
      var wrong = range
      wrong[i] += 35000
      let value = try XCTUnwrap(
        SwingPrediction.combine(base: base, history: wrong, head: head, support: 2))
      XCTAssertNil(value.rangeEstimate)
    }
  }

  func testMissingOrInvalidDataCannotSupplyACorrection() {
    XCTAssertNil(SwingPrediction.combine(base: base, history: range, head: head, support: 1))
    XCTAssertNil(SwingPrediction.combine(base: [], history: range, head: head, support: 5))
    XCTAssertNil(SwingPrediction.combine(base: base, history: range, head: [], support: 5))
    var bad = head
    bad[4] = .nan
    XCTAssertNil(SwingPrediction.combine(base: base, history: range, head: bad, support: 5))
  }

  func testConfirmationUsesTimedGripShaftAndHeadAgreement() {
    let contact = SwingImpact(
      seconds: 1, uncertainty: 0.005, headPixelsPerSecond: nil, headDirectionDegrees: nil)
    let grip = SwingBody(joints: ["leftWrist": Pixel(120, 300)])
    let shaft = SwingShaft(top: Pixel(120, 325), bottom: Pixel(120, 465))
    let samples = (0..<5).map { (1 + Double($0 - 6) / 240, Pixel(120, 500)) }
    func count(_ impact: SwingImpact?, valid: Int, shift: Double = 0, drift: Double = 0) -> Int {
      let frames = samples.enumerated().map { i, point in
        SwingMotion.Frame(
          time: point.0 + shift, pose: i < valid ? grip : nil, shaft: shaft, handSpeed: nil)
      }
      let motion = SwingMotion(
        frames: frames, nominal: 1, contact: impact, reference: nil, poseError: false)
      return SwingPrediction.confirmations(
        motion, samples: samples.map { ($0.0, Pixel(120 + drift, 500)) }, diameter: 10)
    }
    XCTAssertEqual(count(contact, valid: 5), 5)
    XCTAssertEqual(count(contact, valid: 1), 1)
    XCTAssertEqual(count(contact, valid: 5, drift: 20), 0)
    XCTAssertEqual(count(contact, valid: 5, shift: -0.001), 0)
    XCTAssertEqual(count(nil, valid: 5), 0)
  }
}
