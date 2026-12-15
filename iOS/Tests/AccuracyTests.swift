import XCTest

@testable import SwingScope

final class AccuracyTests: XCTestCase {
  func testSignedRowTiming() throws {
    for timing in [-0.0035, 0, 0.004, 0.006] {
      var sweep = SensorSweep()
      for i in 0..<240 {
        let direction = i % 120 < 60 ? 1.0 : -1.0
        let x = 680.0 + 9 * Double(min(i % 120, 120 - i % 120))
        sweep.edges.append(.init(time: Double(i) / 240, x: x,
          skew: 11 + direction * 2160 * timing + 0.05 * sin(Double(i)), polarity: 1))
        if i == 59 { XCTAssertNil(sweep.estimate(limit: 1 / 240)) }
      }
      let t = sweep.estimate(limit: 1 / 240)
      if timing > 0.005 { XCTAssertNil(t) }
      else { XCTAssertEqual(try XCTUnwrap(t), timing, accuracy: 0.00005) }
    }
  }
}

extension AccuracyTests {
  func testScreenHemAndHeading() throws {
    let left = Pixel(120, 350), right = Pixel(840, 354)
    let endpoints = try XCTUnwrap(ScreenHem.fit(left: left, right: right) { x, y in
      if x % 8 == 0 { return 20 }
      return y < 352 ? 220 : 25
    })
    XCTAssertEqual(endpoints.0.y, 352, accuracy: 1.1)
    XCTAssertEqual(endpoints.1.y, 352, accuracy: 1.1)
    XCTAssertNil(ScreenHem.fit(left: left, right: right) { _, _ in 40 })
    var c = Calibration.initial
    c.up = V3(0, 1, 0)
    c.focal = 700
    c.ball = Pixel(450, 460)
    c.matStart = endpoints.0
    c.target = endpoints.1
    c.screenEdge = true
    let pose = try c.solve()
    XCTAssertEqual(pose.forward.z, 1, accuracy: 1e-6)
    XCTAssertEqual(pose.right.x, 1, accuracy: 1e-6)
    c.matStart = right
    c.target = left
    XCTAssertThrowsError(try c.solve())
  }
}
