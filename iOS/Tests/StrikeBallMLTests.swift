import Foundation
import XCTest

@testable import SwingScope

final class StrikeBallMLTests: XCTestCase {
  private let sample = StrikeSample(x: 23.9, y: 30.1, diameter: 17, time: 0.12)

  func testPatchOrientationNormalizationAndBounds() throws {
    var image = Data(repeating: 128, count: 960 * 540)
    image[17 * 960 + 10] = 32
    image[17 * 960 + 37] = 192
    let frame = StrikeCapture.Frame(time: sample.time, pixels: image)
    for direction in [1.0, -1.0] {
      let burst = StrikeCapture(
        frames: [frame], samples: [sample], width: 960, height: 540,
        fov: 64, tilt: 58, roll: 0, direction: direction)
      let patch = try XCTUnwrap(StrikeBallML.crop(sample, frame, burst))
      XCTAssertEqual(patch.count, 28 * 28)
      XCTAssertEqual(patch[0], direction > 0 ? -0.75 : 0.5)
      XCTAssertEqual(patch[27], direction > 0 ? 0.5 : -0.75)
      XCTAssertEqual(patch[28], 0)
      let edge = StrikeSample(x: 12.99, y: 30.1, diameter: 17, time: 0.12)
      XCTAssertNil(StrikeBallML.crop(edge, frame, burst))
      XCTAssertEqual(StrikeBallML.refine(burst).id, burst.id)
    }
  }

  func testSmallCorrectionPreservesPTSAndRejectsInconsistentOutput() throws {
    let output: [Float] = [5, 0.2, -0.3, 0]
    let refined = try XCTUnwrap(StrikeBallML.decode(output, sample: sample, direction: 1))
    XCTAssertEqual(refined.x, 23.74, accuracy: 0.00001)
    XCTAssertEqual(refined.y, 30.18, accuracy: 0.00001)
    XCTAssertEqual(refined.diameter, 17.8, accuracy: 0.00001)
    XCTAssertEqual(refined.time, sample.time)
    let reversed = try XCTUnwrap(StrikeBallML.decode(output, sample: sample, direction: -1))
    XCTAssertEqual(reversed.x, 23.42, accuracy: 0.00001)
    let invalid: [[Float]] = [
      [], [0, 0, 0, 0], [5, .nan, 0, 0], [5, 2, 0, 0], [5, 0, 0, 1],
    ]
    for values in invalid {
      XCTAssertNil(StrikeBallML.decode(values, sample: sample, direction: 1))
    }
  }
}
