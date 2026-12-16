import XCTest

@testable import SwingScope

final class PortraitClubTraceTests: XCTestCase {
  private let address = Pixel(230, 130)
  private let diameter = 10.0

  private func burst(moving: Bool) -> [[UInt8]] {
    var frames = Array(repeating: [UInt8](repeating: 100, count: 464 * 192), count: 16)
    for i in 0..<5 {
      let y = 166 - (moving ? i * 6 : 0)
      for v in (y - 5)...(y + 5) {
        for u in 220...240 {
          frames[i][v * 464 + u] = v >= y ? 30 : 210
        }
      }
    }
    return frames
  }

  func testApproachUsesOnlyEarlyFramesAndPreservesCropCoordinates() throws {
    var frames = burst(moving: true)
    let trace = try XCTUnwrap(
      PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertEqual(trace.points.count, 5)
    XCTAssertLessThan(trace.rmsPixels, 1.5)
    for (i, point) in trace.points.enumerated() {
      XCTAssertEqual(point.x, 230, accuracy: 2)
      XCTAssertEqual(point.y, 166 - Double(i * 6), accuracy: 2)
    }
    for i in 5..<16 { frames[i] = [] }
    let repeated = try XCTUnwrap(
      PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertEqual(repeated.points, trace.points)
    XCTAssertEqual(repeated.rmsPixels, trace.rmsPixels)
  }

  func testApproachRejectsStationaryOrMissingEvidence() {
    var frames = burst(moving: false)
    for i in 5..<16 {
      for y in 112...150 {
        for x in 210...250 { frames[i][y * 464 + x] = 240 }
      }
    }
    XCTAssertNil(PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    frames = burst(moving: true)
    frames[2] = []
    XCTAssertNil(PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertNil(
      PortraitClubTrace.approach(frames: burst(moving: true), address: address, diameter: .nan))
    XCTAssertNil(
      PortraitClubTrace.approach(
        frames: burst(moving: true), address: Pixel(-1, 200), diameter: diameter))
  }
}
