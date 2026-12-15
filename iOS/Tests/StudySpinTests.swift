import XCTest

@testable import SwingScope

final class StudySpinTests: XCTestCase {
  private let launch = Launch(
    mph: 100, elevation: 20, direction: 0, impactSeconds: 1, medianPixelError: 0.4)
  private let delivery = ClubImpact.Delivery(
    speed: 80, path: -4, attack: -3, speedError: 4, count: 8)
  private let baseline = SpinReading(
    source: .estimated, rpm: 3300, axisDegrees: 3, reason: "Test")

  private var model: StudySpin.Model {
    let tree = [
      StudySpin.Model.Node(feature: 6, left: 1, right: 2, threshold: 10, rpm: 4500),
      StudySpin.Model.Node(feature: -2, left: -1, right: -1, threshold: -2, rpm: 4000),
      StudySpin.Model.Node(feature: -2, left: -1, right: -1, threshold: -2, rpm: 5000),
    ]
    return .init(version: 1, degreesPerMM: -0.2, trees: Array(repeating: tree, count: 70))
  }

  func testSignedPlaneAndStrikeTermAffectAxisIndependently() throws {
    let left = try XCTUnwrap(StudySpin.plane(launch: launch, attack: -3, path: -4))
    let right = try XCTUnwrap(StudySpin.plane(launch: launch, attack: -3, path: 4))
    XCTAssertEqual(left, 10.12980271, accuracy: 1e-7)
    XCTAssertEqual(left, -right, accuracy: 1e-10)
    XCTAssertNil(StudySpin.plane(launch: launch, attack: 20, path: 0))
    let fallback = try XCTUnwrap(
      StudySpin.resolve(
        launch: launch, setup: .initial, baseline: baseline, delivery: delivery, model: model))
    let toe = try XCTUnwrap(
      StudySpin.resolve(
        launch: launch, setup: .initial, baseline: baseline, delivery: delivery, toeMM: 10,
        model: model))
    XCTAssertEqual(toe.source, .estimated)
    XCTAssertEqual(fallback.rpm, 5000)
    XCTAssertEqual(toe.rpm, fallback.rpm)
    XCTAssertEqual(try XCTUnwrap(fallback.axisDegrees), left, accuracy: 1e-9)
    XCTAssertEqual(try XCTUnwrap(toe.axisDegrees), left - 2, accuracy: 1e-9)
    XCTAssertNotEqual(toe.reason, fallback.reason)
    XCTAssertEqual(model.rate(launch, path: 4, plane: right), 4000)
  }

  func testCannotOverrideScoringRestrictions() {
    func apply(_ setup: Calibration, _ reading: SpinReading?) -> SpinReading? {
      StudySpin.resolve(
        launch: launch, setup: setup, baseline: reading, delivery: delivery, model: model)
    }
    var setup = Calibration.initial
    XCTAssertNil(apply(setup, nil))
    XCTAssertNil(apply(setup, .none("No read")))
    XCTAssertNil(apply(setup, .init(source: .optical, rpm: 3000, axisDegrees: 8, reason: "Test")))
    setup.opticalOnly = true
    XCTAssertNil(apply(setup, baseline))
    setup.opticalOnly = false
    setup.foam = PracticeBall()
    XCTAssertNil(apply(setup, baseline))
    XCTAssertNil(
      StudySpin.resolve(
        launch: launch, setup: .initial, baseline: baseline, delivery: delivery, model: nil))
    XCTAssertNil(
      StudySpin.resolve(
        launch: launch, setup: .initial, baseline: baseline, delivery: nil, model: model))
    for toe in [51.0, .nan, .infinity] {
      XCTAssertNil(
        StudySpin.resolve(
          launch: launch, setup: .initial, baseline: baseline, delivery: delivery, toeMM: toe,
          model: model))
    }
  }

  func testWeakOrNonfiniteDeliveryIsUnavailable() {
    XCTAssertTrue(StudySpin.reliable(delivery))
    for d in [
      ClubImpact.Delivery(speed: 82, path: 0, attack: 1, speedError: 9, count: 8),
      ClubImpact.Delivery(speed: 80, path: .nan, attack: 0, speedError: 4, count: 8),
      ClubImpact.Delivery(speed: 80, path: 0, attack: 0, speedError: 4, count: 4),
      ClubImpact.Delivery(speed: 14, path: 0, attack: 0, speedError: 2, count: 6),
    ] {
      XCTAssertFalse(StudySpin.reliable(d))
      XCTAssertNil(
        StudySpin.resolve(
          launch: launch, setup: .initial, baseline: baseline, delivery: d, model: model))
    }
  }

  func testMalformedTreesAndWrongVersionRejected() {
    XCTAssertTrue(model.valid)
    XCTAssertFalse(StudySpin.Model(version: 2, degreesPerMM: 0, trees: model.trees).valid)
    XCTAssertFalse(StudySpin.Model(version: 1, degreesPerMM: .nan, trees: model.trees).valid)
    var bad = model.trees
    bad[2][0] = .init(feature: 3, left: 0, right: 1, threshold: 3, rpm: 3300)
    XCTAssertFalse(StudySpin.Model(version: 1, degreesPerMM: 0, trees: bad).valid)
    bad[2][0] = .init(feature: 9, left: 1, right: 2, threshold: 1, rpm: 3300)
    XCTAssertFalse(StudySpin.Model(version: 1, degreesPerMM: 0, trees: bad).valid)
  }

  func testStrikeNeedsBothSidesWithEnoughTimeAndVisibleWidth() throws {
    let samples = [-0.011, -0.005, 0.005, 0.012].map { t in
      StudySpin.Observation(seconds: t, lateralMM: -8 + t * (t < 0 ? 400 : 800))
    }
    let offset = try XCTUnwrap(StudySpin.offset(samples, cosine: 0.8))
    XCTAssertEqual(offset, 10, accuracy: 1e-9)
    XCTAssertNil(StudySpin.offset(Array(samples.dropLast()), cosine: 0.8))
    XCTAssertNil(StudySpin.offset(samples, cosine: 0.39))
    var unsteady = samples
    unsteady[0] = .init(seconds: -0.006, lateralMM: -8)
    XCTAssertNil(StudySpin.offset(unsteady, cosine: 1))
  }
}
