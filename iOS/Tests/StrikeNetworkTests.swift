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

  func testApproachVectorsUseSpeedAndIgnoreAuxiliaryTargets() throws {
    let pair = try XCTUnwrap(
      StrikeDeliveryML.components([1, -1], speedMPS: 50, policy: "standard"))
    XCTAssertEqual(pair.0, hypot(4000, 600), accuracy: 0.01)
    XCTAssertEqual(pair.1, -8.531, accuracy: 0.001)
    let joint = try XCTUnwrap(
      StrikeDeliveryML.components([1, -1, 5, 7, 9, 3], speedMPS: 25, policy: "standard"))
    XCTAssertEqual(joint.0, pair.0 / 2, accuracy: 0.001)
    XCTAssertEqual(joint.1, pair.1, accuracy: 0.001)
    XCTAssertNil(StrikeDeliveryML.components([0.1, 0], speedMPS: 50, policy: "standard"))
    XCTAssertNotNil(StrikeDeliveryML.components([0.1, 0], speedMPS: 50, policy: "extended"))
    XCTAssertNil(StrikeDeliveryML.components([-1, 0], speedMPS: 50, policy: "extended"))
    XCTAssertNil(StrikeDeliveryML.components([1, 0, 0], speedMPS: 50, policy: "extended"))
    XCTAssertNil(StrikeDeliveryML.components([1, 0], speedMPS: 50, policy: nil))
  }

  func testApproachMaskAndSignedTrajectory() {
    let launch = Launch(
      mph: 100, elevation: 20, direction: 2, impactSeconds: 1, medianPixelError: 0)
    let ball = StrikeSample(x: 320, y: 270, diameter: 16, time: 1)
    let missing = StrikeDeliveryML.approachInputs(launch, nil, rest: ball)
    XCTAssertEqual(missing.count, 28)
    XCTAssertEqual(missing[0], 0.89408, accuracy: 0.00001)
    XCTAssertTrue(missing.dropFirst(3).allSatisfy { $0 == 0 })
    let points = [
      StrikeSample(x: 132, y: 225, diameter: 36, time: 0.9875),
      StrikeSample(x: 192, y: 246, diameter: 35, time: 0.991667),
      StrikeSample(x: 252, y: 260, diameter: 34, time: 0.995833),
    ]
    let head = StrikeClub(speedMPS: 38, pathDeg: 3, faceDeg: nil, lateralMM: nil, points: points)
    let full = StrikeDeliveryML.approachInputs(launch, head, rest: ball)
    XCTAssertEqual(full.count, 28)
    XCTAssertEqual(full[19], 1)
    XCTAssertLessThan(full[22], 0)
    XCTAssertGreaterThan(full[25], 0)
  }

  func testApproachPreservesAbstentionsAndOpticalReadings() {
    let launch = Launch(
      mph: 152, elevation: 3.2, direction: 0, impactSeconds: 1, medianPixelError: 0)
    let ball = StrikeSample(x: 320, y: 270, diameter: 16, time: 1)
    let burst = StrikeCapture(
      frames: (0..<8).map {
        StrikeCapture.Frame(time: Double($0) / 240, pixels: Data(), exposure: 1.0 / 6000)
      }, samples: [ball], width: 960, height: 540, fov: 64, tilt: 58, roll: 0, direction: 1)
    let model = StrikeNetwork(
      version: 1, inputs: 28, side: 0, outputs: 2,
      layers: [
        .init(
          op: "dense", weights: [Float](repeating: 0, count: 56), bias: [0.5, 0],
          kernel: nil, stride: nil, pad: nil)
      ], encoding: "extended")
    let rejected = SpinReading.none("Unsupported launch")
    let measured = SpinReading(source: .optical, rpm: 1190, axisDegrees: 8, reason: "Markers")
    for prior in [rejected, measured] {
      XCTAssertEqual(
        StrikeDeliveryML.refineSpin(
          prior, launch: launch, head: nil, burst: burst, model: model), prior)
    }
  }
}
