import XCTest

@testable import SwingScope

final class SwingImpactTests: XCTestCase {
  private typealias Sample = SwingImpact.Sample
  private let address = Pixel(270, 710)
  private let nominal = 2.25
  private let frame = 1.0 / 240

  private func sample(_ tick: Double, _ x: Double, _ y: Double) -> Sample {
    (nominal + tick * frame, Pixel(address.x + x, address.y + y))
  }

  private var ball: [Sample] {
    [sample(0, 0, -6), sample(1, 0, -18), sample(2, 0, -30)]
  }

  private var head: [Sample] {
    [sample(-3, 0, 28), sample(-2, 0, 20), sample(-1, 0, 12), sample(0, 0, 4)]
  }

  private func estimate(_ flight: [Sample], _ club: [Sample]) -> SwingImpact? {
    SwingImpact.estimate(
      ball: flight, head: club, address: address, ballDiameter: 10, nominal: nominal)
  }

  func testBackProjectsBallAndUsesOnlyPreContactHeadMotion() throws {
    let result = try XCTUnwrap(estimate(ball, head + [sample(1, 24, -10)]))
    XCTAssertEqual(result.seconds, nominal - frame / 2, accuracy: 1e-9)
    XCTAssertGreaterThanOrEqual(result.uncertainty, frame)
    XCTAssertEqual(try XCTUnwrap(result.headPixelsPerSecond), 8 * 240, accuracy: 1e-6)
    XCTAssertEqual(try XCTUnwrap(result.headDirectionDegrees), -90, accuracy: 1e-6)
  }

  func testDiagonalDepartureUsesMovieTimingAndBothImageAxes() throws {
    // (3, -4) pixels per interval, with a modest frame-time irregularity.
    let diagonal = [sample(1, 3, -4), sample(1.96, 5.88, -7.84), sample(3, 9, -12)]
    let result = try XCTUnwrap(estimate(diagonal, head))
    XCTAssertEqual(result.seconds, nominal, accuracy: 1e-9)
    let baseline = try XCTUnwrap(estimate(ball, head))
    XCTAssertGreaterThan(result.uncertainty, baseline.uncertainty)
  }

  func testRejectsWagglesMissesAndDistantOrRetreatingHeads() {
    XCTAssertNil(estimate([], head))
    XCTAssertNil(estimate([sample(0, 0, 0), sample(1, 0, 1), sample(2, 0, 0)], head))
    XCTAssertNil(estimate(ball, []))
    XCTAssertNil(estimate(ball, (-3...0).map { sample(Double($0), 1, 3) }))
    XCTAssertNil(estimate(ball, (-3...0).map { sample(Double($0), 32, Double(-8 * $0)) }))
    XCTAssertNil(estimate(ball, (-3...0).map { sample(Double($0), 0, Double(($0 + 3) * 4)) }))
  }

  func testRejectsGapsUnrelatedMovementAndTimingMismatch() {
    XCTAssertNil(estimate([ball[0], ball[1], sample(3, 0, -42)], head))
    XCTAssertNil(estimate(ball, [head[0], head[1], head[3]]))
    XCTAssertNil(estimate([sample(0, 18, -6), sample(1, 18, -18), sample(2, 18, -30)], head))
    XCTAssertNil(estimate([ball[0], sample(1, 8, -18), ball[2]], head))
    XCTAssertNil(estimate([sample(4, 0, -6), sample(5, 0, -18), sample(6, 0, -30)], head))
    XCTAssertNil(estimate([sample(1, 0, -36), sample(2, 0, -48), sample(3, 0, -60)], head))
  }

  func testHeadKinkCanSuppressVelocityWithoutErasingTiming() throws {
    var bent = head
    bent[0] = sample(-3, 18, 20)
    let result = try XCTUnwrap(estimate(ball, bent))
    XCTAssertNil(result.headPixelsPerSecond)
    XCTAssertNil(result.headDirectionDegrees)
  }

  func testRejectsAnInsertedRestAnchorAndSuddenClubJumps() {
    XCTAssertNil(estimate([sample(0, 0, 0), sample(1, 0, -10), sample(2, 0, -20)], head))
    var jump = head
    jump[2] = sample(-1, 0, 78)
    jump[1] = sample(-2, 0, 86)
    XCTAssertNil(estimate(ball, jump))
  }

  func testRejectsMalformedAndOutOfBoundsTracks() {
    XCTAssertNil(estimate([ball[0], ball[0], ball[2]], head))
    XCTAssertNil(estimate(ball, head.reversed()))
    XCTAssertNil(estimate([sample(0, .nan, -6), ball[1], ball[2]], head))
    XCTAssertNil(estimate(ball, head + [sample(.infinity, 0, 0)]))
    XCTAssertNil(estimate(ball, head + [sample(1, 270, 0)]))
    XCTAssertNil(
      SwingImpact.estimate(
        ball: ball, head: head, address: address, ballDiameter: .nan, nominal: nominal))
  }
}
