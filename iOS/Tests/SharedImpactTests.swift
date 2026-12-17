import XCTest

@testable import SwingScope

final class SharedImpactTests: XCTestCase {
  private let readings: [SharedImpact.Field: SharedImpact.Reading] = [
    .mph: .init(145, .tracked), .elevation: .init(14, .tracked), .direction: .init(3.8, .tracked),
    .speed: .init(102, .estimated), .path: .init(3, .estimated), .attack: .init(2, .estimated),
    .face: .init(2, .estimated), .loft: .init(14, .estimated),
    .lateralMM: .init(8, .estimated), .heightMM: .init(7, .estimated),
  ]

  // Zero residuals exercise the exact mechanics fixture. The optional probes
  // carry a nonzero signal through all three layers without private assets.
  private func fixture(
    version: Int = 1, inputs: Int? = nil, correctionInputs: Int? = nil, probes: Bool = false
  ) throws -> Data {
    let width = version == 2 ? 67 : 57
    func network(_ shape: [Int]) -> [[String: Any]] {
      let delivery = shape.last == 7
      return (0..<3).map { i in
        let n = shape[i]
        let m = shape[i + 1]
        var weights = Array(repeating: [Double](repeating: 0, count: n), count: m)
        var bias = [Double](repeating: 0, count: m)
        if probes {
          switch i {
          case 0 where version == 2 && delivery:
            // 1 + path confidence, with zero activation for unknown.
            weights[0][61] = 1
            bias[0] = 1
          case 0 where version == 2:
            // First and last confidence slots feed side spin only.
            weights[0][57] = 2
            weights[0][66] = 1
            bias[0] = 3
          case 1: weights[0][0] = 1
          case 2 where delivery:
            weights[1][0] = 0.25
            bias[1] = 0.25
          case 2: weights[1][0] = 0.05
          default: break
          }
        }
        return ["weights": weights, "bias": bias]
      }
    }
    return try JSONSerialization.data(withJSONObject: [
      "version": version, "modelID": String(repeating: "a", count: 64),
      "delivery": network([inputs ?? width, 64, 48, 7]),
      "correction": network([correctionInputs ?? (width + 12), 64, 48, 2]),
    ])
  }

  func testConfidenceEncodingAndResidualGains() throws {
    let legacy = try XCTUnwrap(SharedImpact.Model.load(fixture(probes: true)))
    let current = try XCTUnwrap(SharedImpact.Model.load(fixture(version: 2, probes: true)))
    func predict(
      _ model: SharedImpact.Model, _ path: SharedImpact.Reading?,
      ball: Double? = nil, height: Double? = nil
    ) throws -> SharedImpact.Prediction {
      var input = readings
      input[.path] = path
      input[.mph] = .init(145, .tracked, confidence: ball)
      input[.heightMM] = .init(7, .estimated, confidence: height)
      return try XCTUnwrap(
        SharedImpact.analyze(
          view: .trail, club: "Driver", readings: input, spin: nil, model: model)?.candidate)
    }
    let unknown = SharedImpact.Reading(3, .estimated)
    let low = SharedImpact.Reading(3, .estimated, confidence: 0)
    let high = SharedImpact.Reading(3, .estimated, confidence: 1)
    let v1 = try predict(legacy, unknown)
    XCTAssertEqual(v1.delivery[.path], 4)
    XCTAssertEqual(try predict(legacy, high, ball: 1, height: 1), v1)

    // Path residual = (2 + confidence) * (1 - confidence) degrees.
    // An unknown input encodes as -1 and keeps unit gain.
    let baseline = try predict(current, unknown)
    XCTAssertEqual(baseline, v1)
    XCTAssertEqual(try predict(current, low).delivery[.path], 5)
    XCTAssertEqual(try predict(current, high).delivery[.path], 3)
    let medium = try predict(current, .init(3, .estimated, confidence: 0.5))
    XCTAssertEqual(medium.delivery[.path], 4.25)
    let missing = try predict(current, nil)
    XCTAssertEqual(missing.delivery[.path], 4.8)
    XCTAssertEqual(try predict(current, .init(3, .inferred, confidence: 1)), missing)
    XCTAssertEqual(try predict(current, .init(23, .estimated, confidence: 1)), missing)

    func side(_ p: SharedImpact.Prediction) -> Double { p.rpm * sin(p.axis * .pi / 180) }
    let ball = try predict(current, unknown, ball: 1)
    let height = try predict(current, unknown, height: 1)
    XCTAssertEqual(ball.delivery, baseline.delivery)
    XCTAssertEqual(height.delivery, baseline.delivery)
    XCTAssertEqual(side(ball) - side(baseline), 200, accuracy: 1e-8)
    XCTAssertEqual(side(height) - side(baseline), 100, accuracy: 1e-8)
  }

  func testConfidenceDecodingPreservesLegacyAndRejectsInvalidSupport() throws {
    func decode(_ json: String) throws -> SharedImpact.Reading {
      try JSONDecoder().decode(SharedImpact.Reading.self, from: Data(json.utf8))
    }
    let legacy = try decode(#"{"value":1,"source":"tracked","errorScale":2}"#)
    XCTAssertNil(legacy.confidence)
    XCTAssertEqual(legacy.errorScale, 2)
    let reading = SharedImpact.Reading(3, .projected, errorScale: 4, confidence: 0.6)
    XCTAssertEqual(
      try JSONDecoder().decode(SharedImpact.Reading.self, from: JSONEncoder().encode(reading)),
      reading)
    for value in [-0.01, 1.01, .nan, .infinity, Double.greatestFiniteMagnitude] {
      XCTAssertNil(SharedImpact.Reading(1, .tracked, confidence: value).confidence)
    }
    XCTAssertNil(try decode(#"{"value":1,"source":"tracked","confidence":null}"#).confidence)
    XCTAssertNil(try decode(#"{"value":1,"source":"inferred","confidence":1}"#).confidence)
    XCTAssertNil(try decode(#"{"value":1,"source":"tracked","confidence":1.5}"#).confidence)
    XCTAssertNil(try decode(#"{"value":1,"source":"tracked","confidence":-0.1}"#).confidence)
    XCTAssertThrowsError(try decode(#"{"value":1,"source":"tracked","confidence":true}"#))
  }

  func testCameraConfidenceUsesOnlySupportedFiniteInputs() throws {
    func speed(error: Double? = nil, quality: Double? = nil) -> Double? {
      SharedImpact.confidence(
        view: .trail, field: .speed, source: .estimated, errorScale: error, quality: quality)
    }
    XCTAssertEqual(speed(), 0.76)
    XCTAssertEqual(speed(error: 4), 0.5)
    XCTAssertEqual(speed(error: 4, quality: 0.25), 0.125)
    XCTAssertEqual(speed(error: 4, quality: 0), 0)
    XCTAssertEqual(speed(error: .greatestFiniteMagnitude), 0)
    XCTAssertEqual(speed(error: .nan, quality: .infinity), speed())
    XCTAssertEqual(speed(error: -.infinity, quality: .nan), speed())
    XCTAssertEqual(speed(error: 0, quality: .greatestFiniteMagnitude), speed())
    XCTAssertNil(SharedImpact.confidence(view: .behind, field: .path, source: .inferred))
    XCTAssertNil(SharedImpact.confidence(view: .close, field: .attack, source: .estimated))
    let edge = SharedImpact.confidence(
      view: .lead, field: .lateralMM, source: .projected, quality: 0.5)
    XCTAssertEqual(try XCTUnwrap(edge), 0.50 * 0.65 * 0.50, accuracy: 1e-12)
  }

  func testNoFeedbackFromRecordedSpinOrDerivedClubFields() throws {
    let model = try XCTUnwrap(SharedImpact.Model.load(fixture()))
    let spin = SpinReading(source: .optical, rpm: 6600, axisDegrees: 31, reason: "Optical")
    for view in SharedImpact.View.allCases {
      let saved = try XCTUnwrap(
        SharedImpact.analyze(
          view: view, club: "Driver", readings: readings, spin: spin, model: model))
      let candidate = try XCTUnwrap(saved.candidate)
      XCTAssertEqual(candidate.rpm, 1694.504, accuracy: 0.001)
      XCTAssertEqual(candidate.axis, -13.107, accuracy: 0.001)
      XCTAssertEqual(saved.spin, spin)
      XCTAssertEqual(saved.optical, spin)
      XCTAssertEqual(
        saved, try JSONDecoder().decode(SharedImpact.self, from: JSONEncoder().encode(saved)))

      var partial = readings
      partial[.face] = nil
      let missing = SharedImpact.analyze(
        view: view, club: "Driver", readings: partial, spin: nil, model: model)
      partial[.face] = .init(18, .inferred)
      let inferred = SharedImpact.analyze(
        view: view, club: "Driver", readings: partial, spin: spin, model: model)
      XCTAssertNotNil(missing?.candidate)
      XCTAssertEqual(missing?.candidate, inferred?.candidate)
      XCTAssertNotEqual(missing?.candidate, candidate)
    }
  }

  func testSafetyGatesAndMissingModel() throws {
    let model = try XCTUnwrap(SharedImpact.Model.load(fixture()))
    XCTAssertNil(try SharedImpact.Model.load(fixture(version: 3)))
    XCTAssertNil(try SharedImpact.Model.load(fixture(version: 2, inputs: 57)))
    XCTAssertNil(try SharedImpact.Model.load(fixture(version: 2, correctionInputs: 69)))
    XCTAssertNil(try SharedImpact.Model.load(fixture(version: 1, inputs: 67)))
    XCTAssertNil(try SharedImpact.Model.load(fixture(version: 1, correctionInputs: 79)))
    XCTAssertNil(try SharedImpact.Model.load(fixture(inputs: 56)))
    XCTAssertNil(SharedImpact.Model.load(Data("{}".utf8)))
    let noModel = SharedImpact.analyze(
      view: .trail, club: "Driver", readings: readings, spin: nil, model: nil)
    XCTAssertNil(noModel?.candidate)
    XCTAssertEqual(noModel?.readings, readings)
    XCTAssertNil(
      SharedImpact.analyze(
        view: .trail, club: "Driver", readings: readings, spin: nil, opticalOnly: true, model: model
      )?.candidate)
    var launchOnly = readings.filter { SharedImpact.Field.allCases.prefix(3).contains($0.key) }
    XCTAssertNil(
      SharedImpact.analyze(
        view: .close, club: "Driver", readings: launchOnly, spin: nil, model: model)?.candidate)
    XCTAssertNil(
      SharedImpact.analyze(
        view: .behind, club: "4 hybrid", readings: readings, spin: nil, model: model)?.candidate)
    launchOnly[.mph] = .init(.nan, .tracked)
    XCTAssertNil(
      SharedImpact.analyze(
        view: .lead, club: "Driver", readings: launchOnly, spin: nil, model: model))
    var inconsistent = readings
    inconsistent[.mph] = .init(60, .tracked)
    XCTAssertNil(
      SharedImpact.analyze(
        view: .trail, club: "Driver", readings: inconsistent, spin: nil, model: model)?.candidate)
  }
}
