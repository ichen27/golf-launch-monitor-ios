import CoreML
import XCTest

@testable import SwingScope

final class RTXBallDetectorTests: XCTestCase {
  private func tensor(_ shape: [NSNumber], value: Float = 0) throws -> MLMultiArray {
    let a = try MLMultiArray(shape: shape, dataType: .float32)
    a.dataPointer.assumingMemoryBound(to: Float.self).update(repeating: value, count: a.count)
    return a
  }

  func testHalfPixelSetupAndRejection() throws {
    let result = try tensor([1, 4])
    XCTAssertNil(try RTXBallDetector.address(result, x: 80, y: 90, gray: true))
    result[0] = 2
    result[1] = -0.5
    result[2] = 0.25
    let mark = try XCTUnwrap(RTXBallDetector.address(result, x: 80, y: 90, gray: true))
    XCTAssertEqual(mark.x, 78.5)
    XCTAssertEqual(mark.y, 91.5)
    XCTAssertEqual(mark.diameter, 11)
    result[1] = 2.1
    XCTAssertNil(try RTXBallDetector.address(result, x: 80, y: 90, gray: false))
    result[1] = NSNumber(value: Float.nan)
    XCTAssertNil(try RTXBallDetector.address(result, x: 80, y: 90, gray: true))
  }

  func testRefinementUsesMostConfidentPeakAndBoundedEdges() throws {
    let heat = try tensor([1, 4, 24, 24])
    for i in 0..<576 { heat[i] = -20 }
    XCTAssertNil(try RTXBallDetector.peak(heat))
    heat[575] = 2
    heat[576 + 575] = 0.5
    heat[1152 + 575] = -0.5
    let peak = try XCTUnwrap(RTXBallDetector.peak(heat))
    XCTAssertEqual(peak.x, 187)
    XCTAssertEqual(peak.y, 182)
    XCTAssertGreaterThan(peak.score, 0.8)
    XCTAssertThrowsError(try RTXBallDetector.peak(tensor([1, 2, 2, 2])))
  }

  func testIndependentJointHeatmapsKeepTheirOwnCenters() throws {
    let heat = try tensor([1, 6, 24, 24])
    for i in 0..<576 {
      heat[i] = -1
      heat[3 * 576 + i] = -1
    }
    heat[1] = 1
    heat[576 + 1] = 0.5
    var obs = try RTXJointEncoder.decode(heat)
    XCTAssertNil(obs.club)
    XCTAssertEqual(try XCTUnwrap(obs.ball).x, 15.5)
    heat[3 * 576 + 24] = 2
    heat[5 * 576 + 24] = 0.25
    obs = try RTXJointEncoder.decode(heat)
    XCTAssertEqual(try XCTUnwrap(obs.club).y, 13.5)
    XCTAssertEqual(try XCTUnwrap(obs.ball).x, 15.5)
    heat[4 * 576 + 24] = -0.75
    XCTAssertNil(try RTXJointEncoder.decode(heat).club)
  }

  func testCameraInputPlanesAndDownsample() throws {
    let pair = try tensor([1, 6, 96, 96])
    var rgb = [UInt8](repeating: 0, count: 192 * 192 * 3)
    rgb[0] = 100
    rgb[1] = 202
    rgb[2] = 255
    RTXBallDetector.half(rgb, into: pair, plane: 3)
    XCTAssertEqual(pair[0].intValue, 0)
    XCTAssertEqual(pair[3 * 96 * 96].intValue, 25)
    XCTAssertEqual(pair[4 * 96 * 96].intValue, 51)
    XCTAssertEqual(pair[5 * 96 * 96].intValue, 64)
  }
}
