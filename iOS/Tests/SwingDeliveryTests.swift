import XCTest

@testable import SwingScope

final class SwingDeliveryTests: XCTestCase {
  private let level = [[0.0, 1, 0], [0, 0, 1], [1, 0, 0]]
  private var points: [Pixel] { stride(from: -10, to: 0, by: 2).map { Pixel(249.5 + Double($0), 149.5) } }

  private func features(
    _ trace: [Pixel]? = nil, address: [Double] = [249.5, 149.5], eye: [Double] = [-2.5, 0, 0.021335],
    matrix: [[Double]]? = nil, focal: Double = 500, offset: [Int] = [20, 330], scan: Double = 0,
    teeMM: Int = 0
  ) -> [Double]? {
    SwingDelivery.features(
      points: trace ?? points, address: address, eye: eye, matrix: matrix ?? level, focal: focal,
      offset: offset, scan: scan, teeMM: teeMM)
  }

  func testPlaneScaleAndScanDirection() throws {
    // A two-pixel step at 2.5 m and 500 px focal length spans 1 cm.
    let x = try XCTUnwrap(features())
    XCTAssertEqual(x.count, 25)
    XCTAssertEqual(Array(x.prefix(5)), [2.5, 1, 0, 0, 0])
    XCTAssertEqual(x[7], 0.01, accuracy: 1e-12)
    XCTAssertEqual(x[9], -0.03, accuracy: 1e-12)
    XCTAssertEqual(x[14], 0, accuracy: 1e-12)
    let scanned = try XCTUnwrap(features(scan: 0.004))
    XCTAssertEqual(scanned[7], 0.01 / (1 - 240 * 0.004 * 2 / 540), accuracy: 1e-12)
  }

  func testObliqueViewMatchesPythonProjectionAndFeatureOrder() throws {
    // Fixed mathematical example with nonzero pitch, yaw, tee height and readout.
    let yaw = 12 * Double.pi / 180
    let tilt = 4 * Double.pi / 180
    let view = [
      [sin(yaw), cos(yaw), 0],
      [sin(tilt) * cos(yaw), -sin(tilt) * sin(yaw), cos(tilt)],
      [cos(tilt) * cos(yaw), -cos(tilt) * sin(yaw), -sin(tilt)],
    ]
    let trace = [Pixel(204, 231), Pixel(224, 218), Pixel(239, 205), Pixel(247, 192), Pixel(252, 170)]
    let result = try XCTUnwrap(
      features(
        trace, address: [248.25, 146], eye: [-2.7, -0.48, 0.90], matrix: view, focal: 670,
        offset: [76, 657], scan: 0.0018, teeMM: 25))
    let reference = [
      2.872132297131, 0.862001351447, -0.108195293749, -0.495224644495, 25,
      -0.009856522149, 0.004107816529, 0.044055683599, 0.050759794839, -0.034962282837,
      -0.202225415115, 0.010678257606, 0.067212052710, 0.205225436386, 0.010955074917,
      -0.160586868851, -0.288976903462, -0.087923658565, -0.244046275465, -0.033042909037,
      -0.199503700194, -0.003654368191, -0.155635588606, 0.014719325989, -0.081486518979,
    ]
    XCTAssertEqual(result.count, reference.count)
    for (value, expected) in zip(result, reference) {
      XCTAssertEqual(value, expected, accuracy: 1e-10)
    }
  }

  func testRejectsInvalidProjectionAndReversedTiming() {
    XCTAssertNil(features(Array(points.dropLast())))
    XCTAssertNil(features([Pixel(0, 256)] + points.dropFirst()))
    XCTAssertNil(features([Pixel(.nan, 20)] + points.dropFirst()))
    XCTAssertNil(features(address: [42]))
    XCTAssertNil(features(eye: [0, 0, 0.021335]))
    XCTAssertNil(features(eye: [0, .infinity, 1]))
    XCTAssertNil(features(matrix: [[1, 0], [0, 1]]))
    XCTAssertNil(features(matrix: [level[0], level[0], level[2]]))
    XCTAssertNil(features(focal: 0))
    XCTAssertNil(features(offset: [0, 850]))
    XCTAssertNil(features(offset: []))
    XCTAssertNil(features(scan: .nan))
    XCTAssertNotNil(features(teeMM: 102))
    XCTAssertNil(features(teeMM: 103))
    XCTAssertNil(features([Pixel(1, 146), Pixel(455, 146)] + points.dropFirst(2), scan: 0.01))
  }

  // A sparse export checks input normalization, row-major multiplication,
  // both rectifiers, output scaling and signed outputs without private weights.
  private func export() -> [String: Any] {
    var a = Array(repeating: [Double](repeating: 0, count: 48), count: 25)
    var b = Array(repeating: [Double](repeating: 0, count: 32), count: 48)
    var c = Array(repeating: [Double](repeating: 0, count: 7), count: 32)
    a[24][47] = 2
    a[24][1] = -2
    b[47][31] = 3
    b[1][31] = 2
    b[47][2] = -3
    c[31][0] = 1
    c[31][4] = -1
    c[2][2] = 1
    var biases = [48, 32, 7].map { [Double](repeating: 0, count: $0) }
    biases[0][47] = 1
    biases[1][31] = -2
    biases[2][4] = 1
    return [
      "weights": [a, b, c], "biases": biases,
      "inputMean": [Double](repeating: 1, count: 25),
      "inputScale": [Double](repeating: 2, count: 25),
      "outputMean": [70, 25, 0, -1, 0, 1, 2],
      "outputScale": [2, 1, 1, 1, 0.5, 1, 1],
    ]
  }

  func testNetworkMatchesKnownDeliveryAndDeclinesInvalidFeatures() throws {
    let data = try JSONSerialization.data(withJSONObject: export())
    let model = try XCTUnwrap(SwingDelivery.Model(data))
    let input = [Double](repeating: 3, count: 25)
    XCTAssertEqual(model.predict(input), [84, 25, 0, -1, -3, 1, 2])
    XCTAssertNil(model.predict([]))
    XCTAssertNil(model.predict([.nan] + input.dropFirst()))
    XCTAssertNil(model.predict([Double](repeating: 500, count: 25)))
  }

  func testIncompatibleOrCorruptExportIsUnavailable() throws {
    XCTAssertNil(SwingDelivery.Model(Data()))
    let invalid: [String: Any] = [
      "weights": [[[1.0]], [[2.0]], [[3.0]]], "biases": [[1.0]],
      "inputMean": [1.0], "outputMean": [1.0], "inputScale": [Double](repeating: 0, count: 25),
      "outputScale": [Double](repeating: -1, count: 7),
    ]
    for (key, value) in invalid {
      var object = export()
      object[key] = value
      let data = try JSONSerialization.data(withJSONObject: object)
      XCTAssertNil(SwingDelivery.Model(data), "Invalid field: \(key)")
    }
  }
}
