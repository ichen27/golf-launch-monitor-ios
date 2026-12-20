import XCTest

@testable import SwingScope

final class RTXMeasurementsTests: XCTestCase {
  private let mat = [UInt8](repeating: 40, count: 192 * 192 * 3)

  private func ball(_ k: Int) -> [UInt8] {
    var rgb = mat
    for dy in -5...5 {
      for dx in -5...5 where dx * dx + dy * dy <= 25 {
        let at = 3 * ((110 - 3 * k + dy) * 192 + 90 + 4 * k + dx)
        for channel in 0..<3 { rgb[at + channel] = 235 }
      }
    }
    return rgb
  }

  private var sequence: [[UInt8]] { Array(repeating: ball(0), count: 8) + (1...8).map(ball) }

  private func fixture(jump: UInt32 = 2) throws -> Data {
    let rows = 14 * 48
    let header: [String: Any] = [
      "view": "trail", "depth": 11, "fields": RTXMeasurements.fields,
      "clubs": (0..<39).map { "club \($0)" },
      "centers": Array(repeating: Array(repeating: 0, count: 108), count: 39),
      "baseline": Array(repeating: Array(repeating: 5, count: 14), count: 39),
      "minimum": Array(repeating: 0, count: 14), "maximum": Array(repeating: 6, count: 14),
      "roots": (0..<rows).map { 3 * $0 },
    ]
    let metadata = try JSONSerialization.data(withJSONObject: header)
    var data = Data("RTXMEAS1".utf8)
    func append(_ x: UInt32) { withUnsafeBytes(of: x.littleEndian) { data.append(contentsOf: $0) } }
    append(UInt32(metadata.count))
    data.append(metadata)
    for _ in 0..<rows {
      append(jump << 16)
      append(Float(12).bitPattern)
      append(0)
      append(Float(-1).bitPattern)
      append(0)
      append(Float(2).bitPattern)
    }
    return data
  }

  func testMovingDiskMustCorroborateTheSameExposureAndCenter() {
    let address = SIMD3<Double>(90, 110, 10)
    let proposed = SIMD2<Double>(110, 95)
    XCTAssertTrue(RTXMeasurements.confirms(proposed, in: ball(5), seated: ball(0), address: address))
    XCTAssertFalse(RTXMeasurements.confirms(proposed, in: ball(2), seated: ball(0), address: address))
    XCTAssertFalse(RTXMeasurements.confirms(proposed, in: ball(0), seated: ball(0), address: address))
    XCTAssertFalse(RTXMeasurements.confirms(proposed, in: [], seated: [], address: address))
  }

  func testFeaturesUseOnlyObservedMotionAtKnownScale() throws {
    let f = try XCTUnwrap(RTXMeasurements.features(seated: ball(0), empty: mat, pass: sequence))
    XCTAssertEqual(f.count, 108)
    XCTAssertEqual(f[0], 90)
    XCTAssertEqual(f[1], 110)
    XCTAssertEqual(f[2], sqrt(81 / Float.pi), accuracy: 1e-5)
    XCTAssertEqual(f[3], 3)
    XCTAssertEqual(f[4], 4)
    XCTAssertEqual(f[5], -3)
    XCTAssertEqual(f[8], 5 * 240 * 0.04267 / (2 * f[2] * 0.44704), accuracy: 0.001)
    XCTAssertEqual(f[39], 8)
    XCTAssertEqual(f[64], 0)
    XCTAssertEqual(f[65], 0)
  }

  func testFallbackRequiresAnAddressAndMotion() throws {
    let seated = ball(0)
    XCTAssertNil(RTXMeasurements.features(seated: seated, empty: nil, pass: sequence))
    let disk = SIMD3<Double>(90, 110, 10)
    XCTAssertNil(
      RTXMeasurements.features(
        seated: seated, empty: nil, pass: Array(repeating: seated, count: 16), address: disk))
    let tracked = (1...8).map { k in SIMD3<Double>(90 + 4 * Double(k), 110 - 3 * Double(k), 10) }
    let f = try XCTUnwrap(
      RTXMeasurements.features(
        seated: seated, empty: nil, pass: sequence, address: disk, tracked: tracked))
    XCTAssertEqual(f[4], 4)
    XCTAssertEqual(f[5], -3)
    XCTAssertEqual(f[39], 8)
    XCTAssertEqual(f[65], 0)
    XCTAssertNil(
      RTXMeasurements.features(seated: seated, empty: mat, pass: Array(sequence.dropLast())))
  }

  func testAggregationClippingAndNoClubSubstitutions() throws {
    let model = try RTXMeasurements(data: fixture(), view: "trail")
    let frames = sequence
    func read(_ height: Double, club: String = "club 1") -> [String: Double]? {
      model.infer(seated: ball(0), empty: mat, pass: frames, club: club, teeMM: height)
    }
    XCTAssertEqual(read(12)?.count, 14)
    XCTAssertEqual(read(12)?["ball_mph"], 4)
    XCTAssertEqual(read(13)?["spin_rpm"], 6)
    XCTAssertNil(read(12, club: "7 iron"))
    XCTAssertNil(read(.nan))
    XCTAssertNil(read(103))
  }

  func testRejectWrongCameraTruncatedAndCorruptTrees() throws {
    let bundle = try fixture()
    XCTAssertThrowsError(try RTXMeasurements(data: bundle, view: "lead"))
    XCTAssertThrowsError(try RTXMeasurements(data: bundle.dropLast(), view: "trail"))
    XCTAssertThrowsError(try RTXMeasurements(data: fixture(jump: 7), view: "trail"))
  }
}
