import CoreGraphics
import CoreVideo
import XCTest

@testable import SwingScope

final class PortraitTriggerTests: XCTestCase {
  private let mark = Pixel(678, 142)

  // The tap is in the original half-scale sensor grid, with portrait display
  // rotation applied later. Paint only the neighborhood sampled by the trigger.
  private func frame(ball: Pixel? = nil, mat: UInt8 = 65, line: Bool = false) throws
    -> CVPixelBuffer
  {
    var raw: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA, nil, &raw),
      kCVReturnSuccess)
    let image = try XCTUnwrap(raw)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(image, []), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(image, []) }
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(image)).assumingMemoryBound(
      to: UInt32.self)
    let stride = CVPixelBufferGetBytesPerRow(image) / 4
    for y in 240..<330 {
      for x in 1310..<1400 {
        let p = Pixel((Double(x) - 0.5) / 2, (Double(y) - 0.5) / 2)
        let white = (ball.map { p.distance($0) < 5.5 } ?? false) || (line && abs(p.x - mark.x) < 2)
        let level: UInt32 = white ? 215 : UInt32(mat)
        base[y * stride + x] = 0xff00_0000 + level * 0x010101
      }
    }
    return image
  }

  private func preview(_ pixel: CVPixelBuffer) throws -> CGImage {
    XCTAssertEqual(CVPixelBufferLockBaseAddress(pixel, .readOnly), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddress(pixel))
    let context = try XCTUnwrap(
      CGContext(
        data: bytes, width: 1920, height: 1080,
        bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(pixel),
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
          | CGBitmapInfo.byteOrder32Little.rawValue))
    return try XCTUnwrap(context.makeImage())
  }

  func testPortraitPreviewSnapCorrectsBothDisplayedAxes() throws {
    let raw = try frame(ball: mark)
    let image = try preview(raw)
    let tap = Pixel(1 - (mark.y + 6.5) / 540, (mark.x - 4.5) / 960)
    let result = try XCTUnwrap(PortraitTrigger.snappedBall(in: image, near: tap))
    XCTAssertEqual(result.x, 1 - (mark.y + 0.5) / 540, accuracy: 1.5 / 540)
    XCTAssertEqual(result.y, (mark.x + 0.5) / 960, accuracy: 1.5 / 960)
    let flat = try frame(mat: 190)
    XCTAssertNil(PortraitTrigger.snappedBall(in: try preview(flat), near: tap))
    XCTAssertNil(PortraitTrigger.snappedBall(in: image, near: Pixel(0, 1)))
    XCTAssertNil(PortraitTrigger.snappedBall(in: image, near: Pixel(.nan, 0.5)))
  }

  private func observe(_ trigger: PortraitTrigger, _ frame: CVPixelBuffer, _ range: Range<Int>)
    -> [PortraitTrigger.State]
  {
    range.map { trigger.observe(frame, at: Double($0) / 240) }
  }

  func testConsecutiveSwingsReacquireBallAtNewPosition() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    let mat = try frame()
    for (i, spot) in [Pixel(677, 144), Pixel(683, 138)].enumerated() {
      let t = 240 * i
      XCTAssertTrue(observe(trigger, mat, t..<t + 40).allSatisfy { $0 == .searching })
      let ready = observe(trigger, try frame(ball: spot), t + 40..<t + 130)
      XCTAssertFalse(ready.prefix(35).contains(.armed))
      XCTAssertEqual(ready.last, .armed)
      XCTAssertLessThan(try XCTUnwrap(trigger.center).distance(spot), 2)
      XCTAssertFalse(observe(trigger, mat, t + 130..<t + 155).contains(.departed))
      let confirmation = observe(trigger, mat, t + 155..<t + 175)
      XCTAssertEqual(confirmation.filter { $0 == .departed }.count, 1)
      XCTAssertEqual(confirmation.last, .searching)
      XCTAssertTrue(observe(trigger, mat, t + 175..<t + 240).allSatisfy { $0 == .searching })
    }
  }

  func testOcclusionVetoAndOriginalTimestamp() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    let ball = try frame(ball: mark)
    let mat = try frame()
    XCTAssertEqual(observe(trigger, ball, 0..<100).last, .armed)
    XCTAssertFalse(observe(trigger, mat, 100..<116).contains(.departed))
    XCTAssertEqual(observe(trigger, ball, 116..<160).last, .armed)
    XCTAssertNil(trigger.impactTime)
    for i in 160..<230 {
      if trigger.observe(mat, at: Double(i) / 240) == .departed {
        XCTAssertEqual(try XCTUnwrap(trigger.impactTime), 159.0 / 240, accuracy: 0.00001)
        XCTAssertNotNil(trigger.center)
        return
      }
    }
    XCTFail("No departure after ball returned and was subsequently struck.")
  }

  func testBlankFrameLineAndCoveredViewDoNotTrigger() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    XCTAssertTrue(observe(trigger, try frame(mat: 240), 0..<80).allSatisfy { $0 == .searching })
    XCTAssertTrue(observe(trigger, try frame(line: true), 80..<160).allSatisfy { $0 == .searching })
    XCTAssertEqual(observe(trigger, try frame(ball: mark), 160..<240).last, .armed)
    let covered = observe(trigger, try frame(mat: 8), 240..<330)
    XCTAssertFalse(covered.contains(.departed))
    XCTAssertEqual(covered.last, .searching)
  }

  func testResetsOnCameraGapAndUnsupportedMarks() throws {
    for invalid in [Pixel(-1, 20), Pixel(959, 539), Pixel(.nan, 1), Pixel(30, .infinity)] {
      XCTAssertThrowsError(try PortraitTrigger(ballRaw: invalid))
    }
    let trigger = try PortraitTrigger(ballRaw: mark)
    let ball = try frame(ball: mark)
    XCTAssertEqual(observe(trigger, ball, 0..<60).last, .armed)
    XCTAssertTrue(observe(trigger, try frame(), 120..<220).allSatisfy { $0 == .searching })
    XCTAssertNil(trigger.center)
    XCTAssertEqual(observe(trigger, ball, 220..<300).last, .armed)
    trigger.reset()
    XCTAssertEqual(trigger.observe(ball, at: 0), .searching)
    XCTAssertNil(trigger.center)
    XCTAssertEqual(trigger.observe(ball, at: .nan), .searching)
  }
}
