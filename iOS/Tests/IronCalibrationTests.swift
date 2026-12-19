import XCTest

@testable import SwingScope

final class IronCalibrationTests: XCTestCase {
  private let head: [Double] = [80, -2, -4, 1, 22, 3, 0]
  private let sample: [Double?] = [3, 6, -4, 3, 20, 0.75, 5]

  private func profile(_ rows: [[Double?]], version: Int = 1) throws -> IronCalibration? {
    struct TestExport: Encodable {
      var modelID = String(repeating: "0", count: 64)
      let version: Int
      let samples: [[Double?]]
    }
    return IronCalibration.load(
      try JSONEncoder().encode(TestExport(version: version, samples: rows)))
  }

  func testViewSpecificGainAndPreservedDirections() throws {
    let model = try XCTUnwrap(profile(Array(repeating: sample, count: 12)))
    for behind in [false, true] {
      let gain = behind ? 0.5 : 2.0 / 3.0
      let result = try XCTUnwrap(model.refine(head, mph: 100, elevation: 20, behind: behind))
      XCTAssertEqual(result[0], 80 - 5 * gain, accuracy: 1e-10)
      XCTAssertEqual(result[4], 22 + 3 * gain, accuracy: 1e-10)
      XCTAssertEqual(result[6], 6 * gain, accuracy: 1e-10)
      for i in [1, 2, 3, 5] { XCTAssertEqual(result[i], head[i]) }
    }
  }

  func testMissingAndSparseFieldsAreNotTreatedAsZeros() throws {
    var rows = Array(repeating: sample, count: 12)
    for i in rows.indices {
      if i >= 4 { rows[i][5] = nil }
      if i >= 5 { rows[i][6] = nil }
    }
    let model = try XCTUnwrap(profile(rows))
    let result = try XCTUnwrap(model.refine(head, mph: 100, elevation: 20, behind: false))
    XCTAssertEqual(result[0], 80)
    XCTAssertEqual(result[4], 23, accuracy: 1e-10)
    XCTAssertEqual(result[6], 4, accuracy: 1e-10)
  }

  func testStopsWholeUpdateAtContactBoundary() throws {
    var edge = head, high = sample
    edge[5] = 32
    high[1] = 15
    let model = try XCTUnwrap(profile(Array(repeating: high, count: 12)))
    let result = try XCTUnwrap(model.refine(edge, mph: 100, elevation: 20, behind: false))
    XCTAssertEqual(hypot(result[5] / 32, result[6] / 17), 1.04, accuracy: 1e-10)
    XCTAssertEqual(result[0], 80 - result[6] * 5 / 8, accuracy: 1e-10)
    XCTAssertEqual(result[4], 22 + result[6] * 3 / 8, accuracy: 1e-10)
    edge[6] = 6
    XCTAssertNil(model.refine(edge, mph: 100, elevation: 20, behind: false))
  }

  func testRefusesUnsupportedModelOrInputs() throws {
    let rows = Array(repeating: sample, count: 12)
    XCTAssertNil(try profile(rows, version: 2))
    XCTAssertNil(try profile(Array(rows.dropLast())))
    for invalid in [[], [nil, 1, 1, 1, 1, nil, nil], [1, 1, 1, 1, 1, 0, 1]] as [[Double?]] {
      XCTAssertNil(try profile(rows + [invalid]))
    }
    let model = try XCTUnwrap(profile(rows))
    XCTAssertNil(model.refine(head, mph: .nan, elevation: 20, behind: false))
    XCTAssertNil(model.refine(head, mph: 100, elevation: 80, behind: false))
    XCTAssertNil(model.refine([], mph: 100, elevation: 20, behind: true))
  }
}
