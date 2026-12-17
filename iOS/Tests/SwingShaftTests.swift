import XCTest

@testable import SwingScope

final class SwingShaftTests: XCTestCase {
  private let head = Pixel(270, 470)
  private let blank = [UInt8](repeating: 128, count: 540 * 960)

  private func segment(
    _ frame: inout [UInt8], degrees: Double, offset: Double = 0, pixels: ClosedRange<Int> = 0...200
  ) {
    let u = sin(degrees * .pi / 180), v = -cos(degrees * .pi / 180)
    for i in pixels {
      // Simulate a dark shaft that catches light halfway up.
      let value: UInt8 = i < 100 ? 40 : 235
      for j in -1...1 {
        let x = head.x + Double(i) * u - (offset + Double(j)) * v
        let y = head.y + Double(i) * v + (offset + Double(j)) * u
        frame[540 * Int(y.rounded()) + Int(x.rounded())] = value
      }
    }
  }

  private func detect(_ frame: [UInt8], grip: Pixel? = nil) -> SwingShaft? {
    SwingShaft.detect(luma: frame, head: head, grip: grip, ballDiameter: 10)
  }

  func testFollowsVisibleShaftInsteadOfConnectingAnchors() throws {
    var frame = blank
    segment(&frame, degrees: -30, offset: -9)
    let line = try XCTUnwrap(detect(frame, grip: Pixel(175, 290)))
    XCTAssertEqual(line.tilt, -30, accuracy: 1.5)
    XCTAssertGreaterThan(line.top.distance(line.bottom), 150)
    XCTAssertGreaterThan(line.bottom.distance(head), 10)
    XCTAssertEqual(try XCTUnwrap(detect(frame)).tilt, -30, accuracy: 1.5)
  }

  func testGripDisambiguatesAHeadAboveTheHands() throws {
    var frame = blank
    segment(&frame, degrees: 135)
    let line = try XCTUnwrap(detect(frame, grip: Pixel(410, 610)))
    XCTAssertGreaterThan(line.top.y, line.bottom.y)
    XCTAssertEqual(line.tilt, 135, accuracy: 1.5)
    XCTAssertNil(detect(frame, grip: Pixel(130, 330)))
  }

  func testLandscapeUsesSensorWidthAndRejectsOutOfBoundsSamples() throws {
    var frame = blank
    for y in 270...470 {
      for x in 749...751 { frame[y * 960 + x] = 45 }
    }
    let club = Pixel(750, 470)
    let line = try XCTUnwrap(SwingShaft.detect(
      luma: frame, head: club, grip: nil, ballDiameter: 10, width: 960, height: 540))
    XCTAssertEqual(line.tilt, 0, accuracy: 1)
    XCTAssertGreaterThan(line.top.distance(line.bottom), 150)
    XCTAssertNil(SwingShaft.detect(luma: frame, head: club, grip: nil, ballDiameter: 10))
    XCTAssertNil(SwingShaft.detect(
      luma: frame, head: Pixel(750, 550), grip: nil, ballDiameter: 10, width: 960, height: 540))
    XCTAssertNil(SwingShaft.detect(
      luma: frame, head: club, grip: nil, ballDiameter: 10, width: .max, height: 960))
  }

  func testDeclinesPlainImageSingleEdgeAndFragment() {
    let grip = Pixel(270, 270)
    XCTAssertNil(detect(blank, grip: grip))
    var frame = blank
    for y in 0..<960 {
      for x in 270..<540 { frame[y * 540 + x] = 21 }
    }
    XCTAssertNil(detect(frame, grip: grip))
    frame = blank
    segment(&frame, degrees: 0, pixels: 65...110)
    XCTAssertNil(detect(frame, grip: grip))
  }

  func testRejectsSeamContinuingThroughHeadAndCompetingLines() {
    var frame = blank
    segment(&frame, degrees: 0, pixels: -100...200)
    XCTAssertNil(detect(frame, grip: Pixel(270, 270)))
    frame = blank
    segment(&frame, degrees: 30)
    segment(&frame, degrees: -30)
    XCTAssertNil(detect(frame))
  }

  func testInvalidObservationAndClippedImage() {
    XCTAssertNil(detect([]))
    XCTAssertNil(detect(blank, grip: head))
    XCTAssertNil(detect(blank, grip: Pixel(.infinity, 2)))
    XCTAssertNil(SwingShaft.detect(luma: blank, head: head, grip: nil, ballDiameter: .nan))
    XCTAssertNil(SwingShaft.detect(luma: blank, head: Pixel(.nan, 2), grip: nil, ballDiameter: 10))
    XCTAssertNil(SwingShaft.detect(luma: blank, head: Pixel(539, 959), grip: nil, ballDiameter: 10))
  }
}
