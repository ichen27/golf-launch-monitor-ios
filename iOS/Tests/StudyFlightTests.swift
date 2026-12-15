import Foundation
import XCTest

@testable import SwingScope

final class StudyFlightTests: XCTestCase {
  private let launch = RegulationProjection.LaunchState(
    mph: 125, elevation: 15, direction: 0, rpm: 3200, axis: 8)
  private let synthetic = RegulationFlight.defaults.map { $0 * 1.05 }

  private func profile(_ values: [Double], kind: String = "primary-flight-v1") throws -> StudyFlight? {
    let data = try JSONSerialization.data(withJSONObject: ["kind": kind, "coefficients": values])
    return StudyFlight(data: data)
  }

  func testInvalidProfilesAndUnsupportedLaunchesAreUnavailable() throws {
    XCTAssertNil(StudyFlight(data: Data()))
    XCTAssertNil(try profile(synthetic, kind: "unknown"))
    XCTAssertNil(try profile(Array(synthetic.dropLast())))
    XCTAssertNil(try profile(synthetic.map { $0 * 10 }))
    let study = try XCTUnwrap(profile(synthetic))
    for value in [0.0, 90, .nan] {
      let bad = RegulationProjection.LaunchState(
        mph: 100, elevation: value, direction: 0, rpm: 3200, axis: 0)
      XCTAssertNil(study.project(bad, optical: false))
    }
    XCTAssertNil(study.project(
      .init(mph: 100, elevation: 10, direction: 0, rpm: -1, axis: 0), optical: true))
  }

  func testStudyProjectionAndSavedTraceMatchPython() throws {
    // Synthetic profile and launch, evaluated using flight.simulate at 10 ms.
    let study = try XCTUnwrap(profile(synthetic))
    let p = try XCTUnwrap(study.project(launch, optical: true))
    XCTAssertTrue(p.usedOpticalSpin)
    XCTAssertEqual(p.modelVersion, StudyFlight.version)
    XCTAssertFalse(p.usesLegacyTranslation)
    XCTAssertEqual(p.carryYards, 180.49192, accuracy: 0.001)
    XCTAssertEqual(p.sideYards, 7.20881, accuracy: 0.001)
    XCTAssertEqual(p.peakFeet, 60.60315, accuracy: 0.001)
    XCTAssertEqual(p.seconds, 4.98080, accuracy: 0.0001)
    XCTAssertEqual(p.landingAngle, 32.67629, accuracy: 0.001)
    XCTAssertEqual(p.stepSeconds, 0.05)
    XCTAssertEqual(p.points.first, .zero)
    XCTAssertEqual(p.points[1].x, 2.679027, accuracy: 0.00001)
    let end = try XCTUnwrap(p.points.last)
    XCTAssertEqual(hypot(end.x, end.y), p.carryYards * 0.9144, accuracy: 1e-8)
    XCTAssertEqual(end.y, p.sideYards * 0.9144, accuracy: 1e-8)
    XCTAssertEqual(end.z, 0)
    let saved = try JSONEncoder().encode(p)
    XCTAssertFalse(String(decoding: saved, as: UTF8.self).contains("coefficients"))
    let loaded = try JSONDecoder().decode(RegulationProjection.self, from: saved)
    XCTAssertEqual(loaded.modelVersion, StudyFlight.version)
    XCTAssertEqual(loaded.points, p.points)
    XCTAssertEqual(loaded.seconds, p.seconds)
  }

  func testGameUsesTheCapturedProjectionAndNeverReplacesMissingStudyData() throws {
    let study = try XCTUnwrap(profile(synthetic))
    let p = try XCTUnwrap(study.project(launch, optical: false))
    XCTAssertEqual(StudyFlight.gameCoefficients(for: p, profile: study), synthetic)
    XCTAssertNil(StudyFlight.gameCoefficients(for: p, profile: nil))
    for version in [0, ClubImpact.version] {
      let saved = try XCTUnwrap(RegulationFlight.flight(launch, optical: false, version: version))
      XCTAssertEqual(StudyFlight.gameCoefficients(for: saved, profile: study),
        RegulationFlight.flightProfile)
    }
    XCTAssertEqual(StudyFlight.gameCoefficients(for: nil, profile: study),
      RegulationFlight.flightProfile)
  }
}
