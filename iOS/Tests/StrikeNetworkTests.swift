import Foundation
import XCTest

@testable import SwingScope

final class StrikeNetworkTests: XCTestCase {
  private func read(_ layers: String, outputs: Int = 1) throws -> StrikeNetwork {
    let data = Data(
      """
      {"version":1,"side":3,"inputs":9,"outputs":\(outputs),"layers":[\(layers)]}
      """.utf8)
    return try JSONDecoder().decode(StrikeNetwork.self, from: data)
  }

  func testPaddedStridedConvolutionAndDenseOrdering() throws {
    let model = try read(
      """
      {"op":"conv","kernel":3,"stride":2,"pad":1,
       "weights":[0,0,0,0,1,0,0,0,0, 0,0,0,0,0,0,0,0,1],"bias":[0,1]},
      {"op":"max"},
      {"op":"dense","weights":[2,3],"bias":[-1]}
      """)
    // First channel sees all four corners, second sees center or padding plus one.
    XCTAssertEqual(model.predict((1...9).map(Float.init)), [35])
    XCTAssertNil(model.predict([1, 2]))
    XCTAssertNil(model.predict([Float](repeating: .nan, count: 9)))
  }

  func testMalformedNetworkAbstains() throws {
    let bad = try read(#"{"op":"dense","weights":[1],"bias":[0]}"#)
    XCTAssertNil(bad.predict((1...9).map(Float.init)))
    let pool = try read(#"{"op":"avg"}"#)
    XCTAssertEqual(pool.predict((1...9).map(Float.init)), [3])
  }

  func testSpinComponentsPreserveSignAndRejectUnsupportedSolutions() throws {
    let vector = try XCTUnwrap(StrikeDeliveryML.decode([1, -1], encoding: "vector"))
    XCTAssertEqual(vector.0, hypot(4000, 600), accuracy: 0.01)
    XCTAssertEqual(vector.1, -8.531, accuracy: 0.001)
    let direct = try XCTUnwrap(StrikeDeliveryML.decode([1, -1], encoding: "direct"))
    XCTAssertEqual(direct.1, -15)
    XCTAssertNil(StrikeDeliveryML.decode([1, 4], encoding: "direct"))
    XCTAssertNil(StrikeDeliveryML.decode([0, 0], encoding: "vector"))
    XCTAssertNil(StrikeDeliveryML.decode([1, 0], encoding: nil))
  }

  func testMissingFaceAndCenteredStrikeAreDistinctInputs() {
    let launch = Launch(
      mph: 100, elevation: 20, direction: 2, impactSeconds: 1, medianPixelError: 0)
    let head = StrikeClub(speedMPS: 35, pathDeg: -1, faceDeg: 2, lateralMM: 0, points: [])
    let partial = StrikeClub(speedMPS: 35, pathDeg: -1, faceDeg: nil, lateralMM: nil, points: [])
    let x = StrikeDeliveryML.inputs(launch, head)
    XCTAssertEqual(x.count, 19)
    XCTAssertEqual(x[6], 0.6, accuracy: 0.0001)
    XCTAssertEqual(Array(x[12...13]), [1, 1])
    XCTAssertEqual(Array(StrikeDeliveryML.inputs(launch, partial)[12...13]), [0, 0])
  }
}
