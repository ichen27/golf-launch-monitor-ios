import Foundation
import XCTest

@testable import SwingScope

final class StrikeCaptureTests: XCTestCase {
  func testAlignmentAndDropRecovery() {
    XCTAssertNil(StrikeProcessor.alignment(tilt: 58, roll: 1))
    for (tilt, roll) in [(30.0, 0.0), (58, 4), (.nan, 0), (60, 180), (90, 0)] {
      XCTAssertNotNil(StrikeProcessor.alignment(tilt: tilt, roll: roll))
    }
    let processor = StrikeProcessor()
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1)
    var mat = [UInt8](repeating: 55, count: 960 * 540)
    for y in 260...280 {
      for x in 310...330 where hypot(Double(x - 320), Double(y - 270)) < 9 {
        mat[960 * y + x] = 222
      }
    }
    var last: StrikeProcessor.Update?
    func frame(_ i: Int, _ revision: Int, tilt: Double = 58) {
      let change = mat.withUnsafeBufferPointer { image in
        processor.observe(
          luma: image.baseAddress!, width: 960, height: 540, stride: 960,
          time: Double(i) / 240, fov: 65, tilt: tilt, roll: 0, aim: aim, revision: revision)
      }
      if let change { last = change }
    }
    for i in 0...25 { frame(i, 0) }
    XCTAssertNotNil(last?.ball)
    frame(26, 1)
    XCTAssertNil(last?.ball)
    for i in 27...50 { frame(i, 1) }
    XCTAssertNotNil(last?.ball)
    frame(59, 1)
    XCTAssertNil(last?.ball)
    for i in 60...90 { frame(i, 1, tilt: 25) }
    XCTAssertNil(last?.ball)
    XCTAssertNil(last?.burst)
  }

  func testExportRetainsNoReadFramesAndSensorTime() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    let frames = [
      StrikeCapture.Frame(time: 5.0, pixels: Data([11, 12]), exposure: 0.00015),
      StrikeCapture.Frame(time: 5.004, pixels: Data([13, 14]), exposure: 0.00016),
    ]
    let burst = StrikeCapture(
      frames: frames, samples: [], width: 2, height: 1, fov: 66,
      tilt: 58, roll: 0, direction: -1)
    let attempt = StrikeAttempt(burst)
    XCTAssertNil(attempt.launch)
    XCTAssertNil(attempt.flight)
    XCTAssertNil(attempt.spin.rpm)
    try burst.save(in: folder, readings: attempt.readings)
    let dir = folder.appendingPathComponent(burst.id.uuidString)
    let data = try Data(contentsOf: dir.appendingPathComponent("capture.json"))
    let metadata = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    XCTAssertEqual(metadata["timesSeconds"] as? [Double], [5, 5.004])
    let exposures = try XCTUnwrap(metadata["deviceExposureSeconds"] as? [Double])
    XCTAssertEqual(exposures.count, 2)
    XCTAssertEqual(try XCTUnwrap(exposures.first), 0.00015, accuracy: 1e-12)
    XCTAssertEqual(try XCTUnwrap(exposures.last), 0.00016, accuracy: 1e-12)
    XCTAssertEqual(
      try Data(contentsOf: dir.appendingPathComponent("frames.gray")), Data([11, 12, 13, 14]))
    XCTAssertThrowsError(try burst.save(in: folder))
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: folder.path).count, 1)
  }

  func testTrailSideExportRecordsCameraAndClubEvenOnMisses() throws {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    for driver in [false, true] {
      let burst = StrikeCapture(
        frames: [], samples: [], width: 960, height: 540, fov: 67, tilt: 52.38, roll: 0,
        direction: 1, close: true, closeDriver: driver)
      let attempt = StrikeAttempt(burst)
      XCTAssertNil(attempt.club)
      XCTAssertNil(attempt.flight)
      try burst.save(in: folder, readings: attempt.readings)
      let url = folder.appendingPathComponent(burst.id.uuidString).appendingPathComponent("capture.json")
      let file = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
      let metadata = try XCTUnwrap(file as? [String: Any])
      XCTAssertEqual(metadata["cameraModel"] as? String, "horizontalClose")
      XCTAssertEqual(metadata["club"] as? String, driver ? "Driver" : "7 iron")
      XCTAssertEqual(metadata["assumedYawDegrees"] as? Double, 19.12)
      XCTAssertNil(attempt.readings["spinRPM"])
      XCTAssertNil(attempt.readings["estimatedLateralMM"])
    }
  }

  func testMissingOrInvalidEstimateDoesNotInventSpin() {
    let fit = StrikeFit(
      version: 1, branches: [.init(count: 14, rpm: [], axis: [])], scaleWeights: [],
      clubWeights: [:])
    let ball = Launch(
      mph: 125, elevation: 16, direction: 3, impactSeconds: 1, medianPixelError: 0.2)
    XCTAssertNil(fit.predict(ball, nil))
  }
}
