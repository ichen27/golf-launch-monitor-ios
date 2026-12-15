import CoreGraphics
import XCTest
import simd

@testable import SwingScope

final class BallSilhouetteTests: XCTestCase {
  private var calibration: Calibration {
    var c = Calibration.initial
    c.up = simd_normalize(V3(0, 1, -0.35))
    c.focal = 700
    c.ball = Pixel(519, 318)
    c.tee = 0.04
    c.readout = 0.002
    return c
  }

  private func preview(withBall: Bool) throws -> CGImage {
    let ctx = try XCTUnwrap(
      CGContext(
        data: nil, width: 1920, height: 1080, bitsPerComponent: 8, bytesPerRow: 1920 * 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    ctx.setFillColor(gray: 0.15, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: 1920, height: 1080))
    if withBall {
      ctx.setFillColor(gray: 1, alpha: 1)
      // Quartz draws from bottom left. Center is (1039.5, 639.5) in image pixels.
      ctx.fillEllipse(in: CGRect(x: 1025, y: 425, width: 30, height: 30))
    }
    return try XCTUnwrap(ctx.makeImage())
  }

  func testRecoversOffCenterBallAndIncludesTeeHeight() throws {
    let frame = try preview(withBall: true)
    let c = calibration
    let result = try XCTUnwrap(BallSilhouette.estimate([frame, frame], setup: c))
    let center = Pixel(519.5, 319.5)
    XCTAssertLessThan(result.ball.distance(center), 0.2)
    let expected = c.tee + radius - simd_dot(c.up, c.ray(center)) * (radius * c.focal / 7.5)
    XCTAssertEqual(result.height, expected, accuracy: 0.015)
    XCTAssertEqual(result.readout, c.readout)
    XCTAssertEqual(result.target, c.target)
    var ground = c
    ground.tee = 0
    let lower = try XCTUnwrap(BallSilhouette.estimate([frame], setup: ground))
    XCTAssertEqual(result.height - lower.height, c.tee, accuracy: 0.0001)
  }

  func testRejectsMissingBallAndUnsupportedSetups() throws {
    let blank = try preview(withBall: false)
    let frame = try preview(withBall: true)
    var c = calibration
    XCTAssertNil(BallSilhouette.estimate([], setup: c))
    XCTAssertNil(BallSilhouette.estimate([blank], setup: c))
    c.foam = PracticeBall()
    XCTAssertNil(BallSilhouette.estimate([frame], setup: c))
    c.foam = nil
    c.ball = Pixel(5, 7)
    XCTAssertNil(BallSilhouette.estimate([frame], setup: c))
  }
}
