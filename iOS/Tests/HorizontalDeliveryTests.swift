import XCTest

@testable import SwingScope

final class HorizontalDeliveryTests: XCTestCase {
  // Synthetic fixtures from course/engine/mechanics.js, dry face and stock
  // mechanics. They test impact conventions independently of camera capture.
  private func launch(_ speed: Double, _ elevation: Double, _ direction: Double) -> Launch {
    Launch(mph: speed, elevation: elevation, direction: direction, impactSeconds: 1,
      medianPixelError: 0.2)
  }

  func testOppositeDriverContactsWithIdenticalLaunch() throws {
    let ball = launch(152.330371, 13.380339, 0)
    for sign in [-1.0, 1.0] {
      let d = try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "Driver", speed: 106, path: 0, attack: 3, face: nil, loft: nil,
        lateralMM: sign * 10, heightMM: 0, source: "Test motion"))
      XCTAssertEqual(d.inferred, [.face, .loft])
      XCTAssertEqual(try XCTUnwrap(d.face), -sign * 2.410219, accuracy: 0.002)
      XCTAssertEqual(try XCTUnwrap(d.loft), 15, accuracy: 0.002)
      let spin = try XCTUnwrap(d.spin(launch: ball, club: "Driver"))
      XCTAssertEqual(spin.source, .estimated)
      XCTAssertEqual(try XCTUnwrap(spin.rpm), 2272.55, accuracy: 1)
      XCTAssertEqual(try XCTUnwrap(spin.axisDegrees), -sign * 18.54337, accuracy: 0.01)
      XCTAssertEqual(try JSONDecoder().decode(HorizontalDelivery.self, from: JSONEncoder().encode(d)), d)
      XCTAssertNil(d.spin(launch: ball, club: "3 wood"))
      XCTAssertNil(d.spin(launch: launch(140, 13.380339, 0), club: "Driver"))
    }
  }

  func testVerticalContactAndCurvedWoodFaceAppliedOnce() throws {
    for (height, ball, rpm, tilt) in [
      (7.0, launch(145.347091, 13.914711, 3.792082), 1694.504, -13.107),
      (-7.0, launch(146.987955, 10.832108, 3.796088), 2536.982, -9.020),
    ] {
      let d = try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "Driver", speed: 102, path: 3, attack: 2, face: 2, loft: 14,
        lateralMM: 8, heightMM: height, source: "Test contact"))
      XCTAssertTrue(d.inferred.isEmpty)
      XCTAssertEqual(d.face, 2)
      XCTAssertEqual(d.loft, 14)
      let spin = try XCTUnwrap(d.spin(launch: ball, club: "Driver"))
      XCTAssertEqual(try XCTUnwrap(spin.rpm), rpm, accuracy: 0.01)
      XCTAssertEqual(try XCTUnwrap(spin.axisDegrees), tilt, accuracy: 0.001)
    }
  }

  func testOpticalConstraintNeverBecomesAnIndependentSpinEstimate() throws {
    let ball = launch(152.330371, 13.380339, 0)
    func fit(_ reading: SpinReading?) throws -> HorizontalDelivery {
      try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "Driver", speed: 106, path: 0, attack: 3, face: nil, loft: nil,
        lateralMM: nil, heightMM: nil, source: "Trail", opticalSpin: reading))
    }
    let plain = try fit(nil)
    XCTAssertNil(plain.lateralMM)
    XCTAssertNil(plain.heightMM)
    XCTAssertFalse(plain.usesOpticalSpin)
    XCTAssertNil(plain.spin(launch: ball, club: "Driver"))
    for sign in [-1.0, 1.0] {
      let observed = try fit(.init(
        source: .optical, rpm: 2272.55, axisDegrees: -sign * 18.54337, reason: "Markers"))
      XCTAssertTrue(observed.usesOpticalSpin)
      XCTAssertTrue(observed.inferred.contains(.lateralMM))
      XCTAssertEqual(try XCTUnwrap(observed.lateralMM), sign * 10, accuracy: 2)
      XCTAssertNil(observed.spin(launch: ball, club: "Driver"))
    }
    let circular = try fit(.init(
      source: .estimated, rpm: 2272.55, axisDegrees: 18.54337, reason: "Prior"))
    XCTAssertFalse(circular.usesOpticalSpin)
    XCTAssertNil(circular.lateralMM)
    XCTAssertNil(circular.spin(launch: ball, club: "Driver"))
    XCTAssertEqual(try fit(nil), plain)
  }

  func testIronMotionWithPerturbedLaunchKeepsUnknownContactMissing() throws {
    // Full launch is 107.21 mph at 21.41° and 1.35° right. Vary all three
    // inputs to check stability away from an exactly simulated observation.
    for error in [-1.0, 0, 1] {
      let ball = launch(107.21 + error, 21.41 - error * 0.25, 1.35 + error * 0.25)
      let d = try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "7 iron", speed: 82, path: 4, attack: -5, face: nil, loft: nil,
        lateralMM: nil, heightMM: nil, source: "Trail"))
      XCTAssertEqual(d.attack, -5)
      XCTAssertEqual(d.path, 4)
      XCTAssertEqual(d.inferred, [.face, .loft])
      XCTAssertEqual(try XCTUnwrap(d.loft), 26, accuracy: 1)
      XCTAssertEqual(try XCTUnwrap(d.face), 1, accuracy: 1)
      XCTAssertNil(d.lateralMM)
      XCTAssertNil(d.heightMM)
      XCTAssertEqual(d.spin(launch: ball, club: "7 iron")?.source, .estimated)
    }
  }

  func testLeadEdgeAndCloseDeliveryRemainDistinct() throws {
    let ball = launch(107.209931, 21.412763, 1.3538)
    for close in [false, true] {
      let d = try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "7 iron", speed: 82, path: 4, attack: nil, face: 1,
        loft: close ? 26 : nil, lateralMM: -9, heightMM: close ? 3 : nil,
        source: close ? "Trail impact" : "Lead projected edge"))
      XCTAssertEqual(try XCTUnwrap(d.attack), -5, accuracy: 1.5)
      XCTAssertTrue(d.inferred.contains(.attack))
      XCTAssertEqual(d.inferred.contains(.loft), !close)
      XCTAssertEqual(d.heightMM, close ? 3 : nil)
      XCTAssertEqual(d.lateralMM, -9)
    }
  }

  func testPartialDeliverySurvivesUnsupportedAndInconsistentInputs() throws {
    let ball = launch(110.05, 20.69, 0)
    func fit(_ club: String, _ speed: Double, _ side: Double?) -> HorizontalDelivery? {
      HorizontalDelivery.fit(
        launch: ball, club: club, speed: speed, path: -2, attack: nil, face: 1,
        loft: nil, lateralMM: side, heightMM: nil, source: "Lead projected edge")
    }
    for (name, speed, side) in [("4 hybrid", 81.0, 5.0), ("7 iron", 30, 5), ("Driver", 81, 48)] {
      let d = try XCTUnwrap(fit(name, speed, side))
      XCTAssertEqual(d.speed, speed)
      XCTAssertEqual(d.path, -2)
      XCTAssertEqual(d.face, 1)
      XCTAssertEqual(d.lateralMM, side)
      XCTAssertTrue(d.inferred.isEmpty)
      XCTAssertNil(d.spin(launch: ball, club: name))
    }
    XCTAssertNil(fit("7 iron", .infinity, 3))
    XCTAssertNil(fit("7 iron", -1, 3))
    let invalid = try XCTUnwrap(fit("7 iron", 81, .nan))
    XCTAssertNil(invalid.lateralMM)
    XCTAssertNil(invalid.spin(launch: ball, club: "7 iron"))
    XCTAssertNoThrow(try JSONEncoder().encode(invalid))
  }

  func testStrikeChangePreservesIndependentSpinBaselineAndUsesSignedComponents() throws {
    let ball = launch(152.330371, 13.380339, 0)
    let baseline = SpinReading(source: .estimated, rpm: 3200, axisDegrees: 4, reason: "Launch only")
    func contact(_ side: Double?, _ high: Double?) throws -> HorizontalDelivery {
      try XCTUnwrap(HorizontalDelivery.fit(
        launch: ball, club: "Driver", speed: 106, path: 0, attack: 3, face: nil, loft: nil,
        lateralMM: side, heightMM: high, source: "Trail"))
    }
    let middle = try contact(0, 0)
    let reference = try XCTUnwrap(middle.spin(launch: ball, club: "Driver"))
    func vector(_ spin: SpinReading) throws -> SIMD2<Double> {
      let angle = try XCTUnwrap(spin.axisDegrees) * .pi / 180
      return SIMD2(cos(angle), sin(angle)) * (try XCTUnwrap(spin.rpm))
    }
    for side in [-10.0, 10.0] {
      let d = try contact(side, 0)
      let full = try XCTUnwrap(d.spin(launch: ball, club: "Driver"))
      let change = try vector(full) - vector(reference)
      let result = try XCTUnwrap(d.adjustedSpin(launch: ball, club: "Driver", baseline: baseline))
      let actual = try vector(result) - vector(baseline)
      XCTAssertEqual(actual.x, change.x, accuracy: 1e-8)
      XCTAssertEqual(actual.y, change.y, accuracy: 1e-8)
      XCTAssertLessThan(actual.y * side, 0)
      XCTAssertNotEqual(result, full)
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline: result))
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline: full))
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline: nil))
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline: .none("Unresolved")))
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline:
        .init(source: .optical, rpm: 2800, axisDegrees: 3, reason: "Markers")))
    }
    for d in try [middle, contact(10, nil), contact(nil, 2)] {
      XCTAssertNil(d.adjustedSpin(launch: ball, club: "Driver", baseline: baseline))
    }
  }

  func testOnlyExplicitProfilesEnterTheFit() {
    XCTAssertEqual(HorizontalDelivery.headGeometry("3 wood")?.mass, 0.216)
    XCTAssertEqual(HorizontalDelivery.headGeometry("5 wood")?.mass, 0.222)
    XCTAssertEqual(HorizontalDelivery.headGeometry("GW 50°")?.depth, 0.006)
    XCTAssertNil(HorizontalDelivery.headGeometry("GW 60°"))
    XCTAssertNil(HorizontalDelivery.headGeometry("2 iron"))
    XCTAssertNil(HorizontalDelivery.headGeometry(""))
  }

  func testLeadPrefersBestAvailableClubEvidenceEvenWithUnsortedExports() {
    let launch = Launch(mph: 110, elevation: 18, direction: 1, impactSeconds: 0, medianPixelError: 0.1)
    let head = StrikeClub(speedMPS: 36, pathDeg: 2, faceDeg: 1, lateralMM: -5, points: [])
    func branch(_ n: Int) -> StrikeFit.Branch {
      var rate = [Double](repeating: 0, count: n)
      var axis = rate
      rate[0] = 4000
      if n >= 14 { rate[9] = 1000; axis[10] = 10 }
      if n == 19 { rate[17] = 400; axis[14] = -10 }
      return .init(count: n, rpm: rate, axis: axis)
    }
    let fit = StrikeFit(version: 1, branches: [branch(9), branch(14), branch(19)],
      scaleWeights: [], clubWeights: [:])
    XCTAssertEqual(fit.predict(launch, nil)?.rpm, 4000)
    XCTAssertNil(fit.predict(launch, nil, requiresClub: true))
    let path = StrikeClub(speedMPS: 36, pathDeg: 2, faceDeg: nil, lateralMM: nil, points: [])
    XCTAssertEqual(fit.predict(launch, path)?.rpm, 4900)
    XCTAssertEqual(fit.predict(launch, path)?.axisDegrees, 2)
    XCTAssertEqual(fit.predict(launch, head)?.rpm, 4800)
    XCTAssertEqual(fit.predict(launch, head)?.axisDegrees, 1)
  }
}
