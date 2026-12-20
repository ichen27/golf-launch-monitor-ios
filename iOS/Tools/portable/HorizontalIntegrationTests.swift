import XCTest

@testable import SwingScope

final class HorizontalIntegrationTests: XCTestCase {
  func testCameraInputsReachTheContactModel() throws {
    // Centered 85 mph 7 iron from NativePhysics.impact("7 iron", 85, -1, -3, 0, 25).
    let launch = Launch(
      mph: 116.45137, elevation: 20.8638, direction: -0.16513,
      impactSeconds: 0.03, medianPixelError: 0.2)
    let head = StrikeClub(
      speedMPS: 85 * 0.44704, pathDeg: -1, faceDeg: 0, lateralMM: 0,
      points: [], heightMM: 0, loftDeg: 25)
    var burst = StrikeCapture(
      frames: [], samples: [], width: 960, height: 540,
      fov: 65, tilt: 60, roll: 0, direction: 1, club: "7 iron")
    let lead = try XCTUnwrap(StrikeAttempt.delivery(burst, launch, head))
    XCTAssertEqual(lead.speed, 85, accuracy: 0.0001)
    XCTAssertEqual(lead.path, -1)
    XCTAssertEqual(lead.lateralMM, 0)
    XCTAssertTrue(lead.inferred.isEmpty)
    XCTAssertNil(lead.spin(launch: launch, club: "7 iron"))
    XCTAssertNil(lead.spin(launch: launch, club: "Driver"))

    let spin = SpinReading(source: .optical, rpm: 4204, axisDegrees: 2.074, reason: "Test")
    let marked = try XCTUnwrap(StrikeAttempt.delivery(burst, launch, head, optical: spin))
    XCTAssertFalse(marked.usesOpticalSpin)
    XCTAssertNil(marked.spin(launch: launch, club: "7 iron"))

    burst.club = nil
    burst.close = true
    let close = try XCTUnwrap(StrikeAttempt.delivery(burst, launch, head))
    let estimate = try XCTUnwrap(close.spin(launch: launch, club: "7 iron"))
    XCTAssertEqual(estimate.source, .estimated)
    XCTAssertEqual(try XCTUnwrap(estimate.rpm), 4204, accuracy: 500)
    XCTAssertNil(StrikeAttempt.delivery(burst, nil, head))
    XCTAssertNil(StrikeAttempt.delivery(burst, launch, nil))
    burst.foam = PracticeBall(grams: 7)
    XCTAssertNil(StrikeAttempt.delivery(burst, launch, head))
  }
}
