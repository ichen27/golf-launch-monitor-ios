import Foundation
import XCTest

@testable import SwingScope

final class BehindVideoModelTests: XCTestCase {
  private let zero = [Double](repeating: 0, count: 8)
  private let one = [Double](repeating: 1, count: 8)

  private func head(_ bias: Double = 0) -> BehindVideoModel.Head {
    .init(version: 1, mean: zero, scale: one, weights: zero, bias: bias)
  }

  private func frames(leave: Bool) -> [[UInt8]] {
    let empty = [UInt8](repeating: 20, count: 192 * 192 * 3)
    var ball = empty
    for y in 102...114 {
      for x in 90...102 {
        let p = (y * 192 + x) * 3
        for i in 0...2 { ball[p + i] = 245 }
      }
    }
    return (0..<16).map { leave && $0 >= 8 ? empty : ball }
  }

  func testChangesAtTheBallAreMeasuredThroughTheEndOfThePass() throws {
    let still = try XCTUnwrap(BehindVideoModel.cropFeatures(frames(leave: false)))
    let moved = try XCTUnwrap(BehindVideoModel.cropFeatures(frames(leave: true)))
    XCTAssertEqual(still.count, 8)
    XCTAssertEqual(still[3], 0, accuracy: 1e-7)
    XCTAssertGreaterThan(moved[3], 0.5)
    XCTAssertGreaterThan(moved[5], 0.5)
    XCTAssertNil(BehindVideoModel.cropFeatures(Array(frames(leave: true).dropLast())))
    var malformed = frames(leave: true)
    malformed[7] = []
    XCTAssertNil(BehindVideoModel.cropFeatures(malformed))
  }

  func testHeaderAndBoundedNormalizedScore() throws {
    let head = BehindVideoModel.Head(
      version: 1, mean: zero, scale: one, weights: [1] + Array(zero.dropFirst()), bias: -1)
    XCTAssertEqual(
      try XCTUnwrap(head.score([100] + Array(zero.dropFirst()))),
      1 / (1 + exp(-2.0)), accuracy: 1e-12)
    XCTAssertNil(head.score([.nan] + Array(zero.dropFirst())))
    XCTAssertNil(head.score([1]))
    XCTAssertFalse(
      BehindVideoModel.Head(
        version: 1, mean: zero, scale: zero, weights: one, bias: 1
      ).valid)
    XCTAssertFalse(
      BehindVideoModel.Head(
        version: 2, mean: zero, scale: one, weights: one, bias: 1
      ).valid)
  }

  func testMissingFramesPoseAndAmbiguousScoresAreUnclear() {
    let body = SwingBody(joints: [
      "leftHip": Pixel(260, 470), "leftShoulder": Pixel(260, 360),
      "leftAnkle": Pixel(260, 800), "leftWrist": Pixel(280, 470),
    ])
    let poses = [SwingBody?](repeating: body, count: 11)
    let pass = frames(leave: true)
    for (bias, expected): (Double, BehindVideoModel.Verdict) in [
      (3, .likelyHit), (-3, .unlikelyHit), (0, .unclear),
    ] {
      let model = BehindVideoModel(crop: head(), fusion: head(bias))
      XCTAssertEqual(model.predict(poses: poses, frames: pass), expected)
      XCTAssertEqual(model.predict(poses: poses, frames: []), .unclear)
      XCTAssertEqual(model.predict(poses: [], frames: pass), .unclear)
      XCTAssertEqual(model.predict(poses: Array(repeating: nil, count: 11), frames: pass), .unclear)
    }
  }

  func testVideoVerdictNeverOverridesConfirmation() throws {
    let contact = BehindContact.Evidence(atMarker: 0.93, nextFrame: 0.96, threshold: 0.9)
    for verdict: BehindVideoModel.Verdict? in [.likelyHit, .unlikelyHit, .unclear, nil] {
      for outgoing in [true, false] {
        let strike = BehindStrike(
          motion: .swing, contact: contact, outgoing: outgoing, video: verdict)
        let saved = try JSONDecoder().decode(BehindStrike.self, from: JSONEncoder().encode(strike))
        XCTAssertEqual(saved.video, verdict)
        XCTAssertEqual(saved.supported, outgoing)
      }
    }
  }
}
