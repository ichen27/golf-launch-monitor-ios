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

  private func projectedSphere(_ center: V3, up: V3, focal: Double, brightness: CGFloat = 1)
    throws -> CGImage
  {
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
    ctx.setFillColor(gray: brightness, alpha: 1)
    ctx.fillPath()
    return try XCTUnwrap(ctx.makeImage())
  }

  func testLandscapeMeasuresDropAcrossMountsAndImpreciseTaps() throws {
    // Lead, close Lead, and Trail at two different working distances.
    // The same setup with the ball on a tee must return *less* than lens height.
    let cases = [
      (55.0, 1.12, 0.75, -0.35, 0.0), (68, 0.56, 0.26, 0.10, 0),
      (68, 0.56, 0.26, 0.32, 0),
      (25, 0.90, 1.90, 0.67, 0), (22, 1.10, 2.65, -0.27, 0.04)
    ]
    for (degrees, height, range, lateral, tee) in cases {
      let t = degrees * .pi / 180
      let up = V3(0, cos(t), -sin(t))
      let center = V3(lateral, range * sin(t), range * cos(t)) - up * (height - tee - radius)
      let focal = 680.0
      let expected = Pixel(479.5 + focal * center.x / center.z, 269.5 - focal * center.y / center.z)
      let seed = Pixel(expected.x - 3.5, expected.y + 2.5)
      let frame = try projectedSphere(center, up: up, focal: focal, brightness: 0.45)
      let fit = try XCTUnwrap(BallSilhouette.landscapeFit(frame, at: seed, up: up, focal: focal))
      XCTAssertLessThan(fit.center.distance(expected), 0.30)
      XCTAssertEqual(fit.drop, height - tee, accuracy: 0.015)
    }
  }

  func testLandscapeRejectsMisplacedTapUnsupportedPoseAndImpostors() throws {
    let c = calibration
    let frame = try preview(withBall: true)
    XCTAssertNil(BallSilhouette.landscapeFit(frame, at: Pixel(528, 319), up: c.up, focal: c.focal))
    XCTAssertNil(BallSilhouette.landscapeFit(frame, at: c.ball, up: V3(-1, 0, 0), focal: c.focal))
    XCTAssertNil(BallSilhouette.landscapeFit(frame, at: c.ball, up: c.up, focal: .nan))
    XCTAssertNil(BallSilhouette.landscapeFit(frame, at: Pixel(.nan, 10), up: c.up, focal: c.focal))
    let ctx = try XCTUnwrap(CGContext(
      data: nil, width: 1920, height: 1080, bitsPerComponent: 8, bytesPerRow: 1920 * 4,
      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    func assertNoFit() throws {
      let image = try XCTUnwrap(ctx.makeImage())
      XCTAssertNil(BallSilhouette.landscapeFit(image, at: c.ball, up: c.up, focal: c.focal))
    }
    ctx.setFillColor(gray: 0.15, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: 1920, height: 1080))
    try assertNoFit()
    let box = CGRect(x: 1025, y: 425, width: 30, height: 30)
    ctx.setStrokeColor(gray: 1, alpha: 1)
    ctx.setLineWidth(3)
    ctx.strokeEllipse(in: box)
    try assertNoFit()
    ctx.setFillColor(gray: 1, alpha: 1)
    ctx.fill(box.insetBy(dx: -3, dy: -3))
    try assertNoFit()
    ctx.fill(CGRect(x: 0, y: 422, width: 1920, height: 36))
    try assertNoFit()
  }

  func testRecoverClearanceFromProjectedSphereOnAndAboveMat() throws {
    // Render the angular silhouette independently of the contour fit. Moving
    // the ball downrange must not be interpreted as lifting it onto a tee.
    let up = V3(-1, 0, 0)
    let focal = 680.0
    func observe(bottom: Double, range: Double) throws -> Double {
      let center = V3(0.90 - radius - bottom, 0.48, range)
      let expected = Pixel(479.5 + focal * center.x / range, 269.5 - focal * center.y / range)
      let frame = try projectedSphere(center, up: up, focal: focal)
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
