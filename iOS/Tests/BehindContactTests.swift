import Foundation
import XCTest

@testable import SwingScope

final class BehindContactTests: XCTestCase {
  private let impact = 2.0
  private func frames(fps: Double = 240) -> [RTXInference.Frame] {
    (0..<24).map { i in
      .init(time: impact + Double(i - 10) / fps, rgb: [UInt8(i)])
    }
  }

  func testOnlyTwoOverlappingPassesAtMarkerAndFollowingTick() throws {
    var inputs = [[UInt8]]()
    let evidence = try XCTUnwrap(BehindContact.evidence(
      frames: frames(), impact: impact, threshold: 0.9
    ) { pass in
      inputs.append(pass.flatMap { $0 })
      return inputs.count == 1 ? 0.78 : 0.99
    })
    XCTAssertEqual(inputs, [Array(3...18), Array(4...19)])
    XCTAssertEqual(evidence.atMarker, 0.78)
    XCTAssertEqual(evidence.nextFrame, 0.99)
    XCTAssertEqual(evidence.firstSupportingFrameOffset, 1)
    XCTAssertTrue(evidence.supported)
    XCTAssertEqual(
      try JSONDecoder().decode(BehindContact.Evidence.self, from: JSONEncoder().encode(evidence)),
      evidence)
  }

  func testUsesPackThresholdAndDoesNotSearchForLaterPeak() throws {
    let first = try XCTUnwrap(BehindContact.evidence(
      frames: frames(), impact: impact, threshold: 0.75
    ) { pass in pass[7][0] == 10 ? 0.75 : 0.99 })
    XCTAssertEqual(first.firstSupportingFrameOffset, 0)
    let low = try XCTUnwrap(BehindContact.evidence(
      frames: frames(), impact: impact, threshold: 0.9
    ) { pass in pass[7][0] > 11 ? 1 : 0.89 })
    XCTAssertFalse(low.supported)
    XCTAssertNil(low.firstSupportingFrameOffset)
  }

  func testBothPassesMustHaveContiguousNativeTiming() {
    var dropped = frames()
    dropped.remove(at: 10)
    var gapAtEnd = frames()
    gapAtEnd.remove(at: 19)
    var duplicate = frames()
    duplicate[10] = duplicate[9]
    var nonfinite = frames()
    nonfinite[9] = .init(time: .nan, rgb: [])
    for samples in [
      frames(fps: 60), dropped, gapAtEnd, duplicate, nonfinite, Array(frames().prefix(19)),
    ] {
      XCTAssertNil(BehindContact.evidence(
        frames: samples, impact: impact, threshold: 0.9
      ) { _ in
        XCTFail("Invalid timing should never reach the model")
        return 1
      })
    }
  }

  func testUnknownIsDistinctFromBelowThreshold() async {
    let missing = await BehindContact.assess(
      movie: URL(fileURLWithPath: "/missing.mov"), anchor: Pixel(700, 200),
      impact: impact, directory: nil)
    XCTAssertNil(missing)
    for bad: Double? in [nil, .nan, -.infinity, 1.1, -0.1] {
      XCTAssertNil(BehindContact.evidence(
        frames: frames(), impact: impact, threshold: 0.9
      ) { pass in pass[7][0] == 10 ? 0.99 : bad })
    }
    for threshold in [0.0, 1.1, .nan] {
      XCTAssertNil(BehindContact.evidence(
        frames: frames(), impact: impact, threshold: threshold
      ) { _ in 1 })
    }
  }
}
