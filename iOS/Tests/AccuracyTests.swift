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
