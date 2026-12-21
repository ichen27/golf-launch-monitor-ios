import XCTest
import simd
@testable import SwingScope

final class StereoTrialTests: XCTestCase {
  private func cadence(fps: Double = 240, skip: Int = -1) -> StereoCadence {
    var data = StereoCadence()
    for i in 0...144 where i != skip { data.append(Double(i) / fps) }
    return data
  }

  func testObservedRateRejectsFallbackAndBadTimestamps() {
    XCTAssertTrue(cadence().sustained240)
    XCTAssertFalse(cadence(fps: 120).sustained240)
    var data = cadence()
    data.append(0.6)
    XCTAssertFalse(data.sustained240)
    var gap = cadence()
    gap.append(0.614)
    XCTAssertFalse(gap.sustained240)
    XCTAssertFalse(StereoCadence().sustained240)
  }

  func testPreviousFloorReportDecodesWithoutGridDiagnostics() throws {
    let json = #"{"heightMeters":0.9,"accepted":true,"reason":"OK","pairsUsed":3,"matches":240}"#
    let result = try JSONDecoder().decode(StereoFloorResult.self, from: Data(json.utf8))
    XCTAssertNil(result.fits)
    XCTAssertEqual(result.heightMeters, 0.9)
  }

  func testHeightNeedsStableTransferAndRejectsMovementPermanently() throws {
    let f = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1200, fy: 1200,
      cx: 960, cy: 540, pts: 0.0)
    let p = StereoPair(main: f, ultra: f, rotation: matrix_identity_double3x3,
      translation: SIMD3(0.017, 0, 0), up: SIMD3(-1, 0, 0))
    var trial = StereoTrial()
    trial.pairs = Array(repeating: .init(p), count: 3)
    trial.floor = StereoFloorResult(heightMeters: 0.91, accepted: true, reason: "Test")
    trial.highSpeed = .init(f)
    trial.configuredFPS = 240
    trial.cadence = cadence()
    trial.checkGravity(p.up)
    XCTAssertNil(trial.candidateMeters)
    trial.stillness = StereoHandoffResult(accepted: true)
    trial.handoff = StereoHandoffResult(accepted: true)
    XCTAssertEqual(trial.candidateMeters, 0.91)
    trial.sparseFloor = trial.floor
    trial.floor = StereoFloorResult(reason: "Unstable")
    XCTAssertNil(trial.candidateMeters)
    trial.floor = trial.sparseFloor
    trial.checkGravity(SIMD3(-0.99, 0, 0.1))
    trial.checkGravity(p.up)
    XCTAssertNil(trial.candidateMeters)
    let data = try JSONEncoder().encode(trial)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("luma"))
    XCTAssertTrue(try JSONDecoder().decode(StereoTrial.self, from: data).invalidated)
  }
}
