import XCTest

@testable import SwingScope

final class BehindSwingMotionTests: XCTestCase {
  private func body(_ lift: Double, x: Double = 210, wide: Bool = false) -> SwingBody {
    let wrist = Pixel(x + 30, 540 - lift * 300)
    return SwingBody(joints: [
      "leftHip": Pixel(x, 540),
      "leftShoulder": Pixel(x + 45, 440),
      "leftAnkle": Pixel(x, 740),
      "leftWrist": wrist,
      "rightWrist": Pixel(wrist.x + (wide ? 100 : 10), wrist.y),
    ])
  }

  private func arc(_ lifts: [Double]) -> [SwingBody?] {
    lifts.map { body($0) }
  }

  func testFullAndShortArcsProvideMotionButDoNotAssertContact() {
    let full = arc([0.4, 0.6, 0.55, 0.45, 0.13, 0.04, 0.08, 0.25, 0.41, 0.59, 0.6])
    let chip = arc([0.08, 0.18, 0.19, 0.15, 0.02, 0.0, -0.02, 0.05, 0.09, 0.15, 0.14])
    XCTAssertEqual(BehindSwingMotion.classify(full), .swing)
    XCTAssertEqual(BehindSwingMotion.classify(chip), .swing)
    // One obscured wrist pair during the through swing is common down the line.
    var partial = chip
    partial[7] = nil
    XCTAssertEqual(BehindSwingMotion.classify(partial), .swing)
  }

  func testWaggleAndSeparatedHandsAtRetrievalAreNotSwings() {
    let waggle = arc([0.04, 0.02, 0.03, 0.01, 0, -0.03, -0.01, 0, 0.03, 0, 0])
    let retrieval: [SwingBody?] = BehindSwingMotion.offsets.map { _ in body(0.1, wide: true) }
    XCTAssertEqual(BehindSwingMotion.classify(waggle), .noSwing)
    XCTAssertEqual(BehindSwingMotion.classify(retrieval), .noSwing)
  }

  func testNoSinglePhaseOrOutlierCanProveASwing() {
    let stop = arc([0.2, 0.3, 0.4, 0.3, 0.11, 0.05, 0, 0, 0, 0, 0])
    let glitch = arc([0, 0, 0.6, 0, 0, 0, 0, 0, 0.4, 0, 0])
    XCTAssertEqual(BehindSwingMotion.classify(stop), .unknown)
    XCTAssertEqual(BehindSwingMotion.classify(glitch), .unknown)
    XCTAssertEqual(BehindSwingMotion.classify([]), .unknown)
    let absent = [SwingBody?](repeating: nil, count: BehindSwingMotion.offsets.count)
    XCTAssertEqual(BehindSwingMotion.classify(absent), .unknown)
    var gap = arc([0.4, 0.6, 0.55, 0.45, 0.13, 0.04, 0.08, 0.25, 0.41, 0.59, 0.6])
    gap[4] = nil
    gap[5] = nil
    XCTAssertEqual(BehindSwingMotion.classify(gap), .unknown)
  }

  func testMovingAcrossTheFrameDuringAnApparentArcIsInconclusive() {
    let lifts = [0.3, 0.6, 0.5, 0.35, 0.15, 0.04, 0.08, 0.22, 0.35, 0.5, 0.6]
    let walking: [SwingBody?] = lifts.enumerated().map { i, lift in
      body(lift, x: 120 + Double(i) * 24)
    }
    XCTAssertEqual(BehindSwingMotion.classify(walking), .unknown)
  }

  func testMissingMovieOrInvalidMarkerGivesUnknown() async {
    let movie = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    for marker in [Double.nan, -1, 0.1, 2] {
      let samples = await BehindSwingMotion.samples(movie: movie, impact: marker)
      XCTAssertTrue(samples.isEmpty)
      let evidence = await BehindSwingMotion.assess(movie: movie, impact: marker)
      XCTAssertEqual(evidence, .unknown)
    }
  }
}
