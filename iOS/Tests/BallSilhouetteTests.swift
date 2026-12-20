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

  func testRecoverClearanceFromProjectedSphereOnAndAboveMat() throws {
    // Render the angular silhouette independently of the contour fit. Moving
    // the ball downrange must not be interpreted as lifting it onto a tee.
    let up = V3(-1, 0, 0)
    let focal = 680.0
    func observe(bottom: Double, range: Double) throws -> Double {
      let center = V3(0.90 - radius - bottom, 0.48, range)
      let expected = Pixel(479.5 + focal * center.x / range, 269.5 - focal * center.y / range)
      let ctx = try XCTUnwrap(CGContext(
        data: nil, width: 1920, height: 1080, bitsPerComponent: 8, bytesPerRow: 1920 * 4,
        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
      ctx.setFillColor(gray: 0.15, alpha: 1)
      ctx.fill(CGRect(x: 0, y: 0, width: 1920, height: 1080))
      let axis = simd_normalize(center)
      let horizontal = simd_normalize(simd_cross(axis, up))
      let vertical = simd_cross(axis, horizontal)
      let angle = asin(radius / simd_length(center))
      for i in 0..<180 {
        let a = Double(i) * .pi / 90
        let ray = axis + tan(angle) * (horizontal * cos(a) + vertical * sin(a))
        let point = CGPoint(x: 960 + 2 * focal * ray.x / ray.z, y: 540 + 2 * focal * ray.y / ray.z)
        if i == 0 { ctx.move(to: point) } else { ctx.addLine(to: point) }
      }
      ctx.closePath()
      ctx.setFillColor(gray: 1, alpha: 1)
      ctx.fillPath()
      let frame = try XCTUnwrap(ctx.makeImage())
      return try XCTUnwrap(BallSilhouette.portraitDrop(frame, at: expected, up: up, focal: focal, foam: nil))
    }
    let lens = try observe(bottom: 0, range: 2.5)
    XCTAssertEqual(lens, 0.90, accuracy: 0.012)
    for mm in [0, 35, 70] {
      let drop = try observe(bottom: Double(mm) / 1000, range: 2.65)
      let height = try XCTUnwrap(PortraitHeightSamples.clearance(lens: lens, drop: drop))
      XCTAssertEqual(height, mm, accuracy: 5)
    }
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
