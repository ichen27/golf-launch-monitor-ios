import AVFoundation
import XCTest

@testable import SwingScope

final class FullSwingTests: XCTestCase {
  func testPortraitZoneDrawingAndRotation() throws {
    let point = Pixel(0.70, 0.705)
    let tapped = PortraitZone.drawing(from: point, to: point)
    XCTAssertTrue(tapped.contains(FullSwingViewpoint.trailArm.rawPoint(point)))
    XCTAssertEqual(tapped.maxX - tapped.minX + 1, 250)
    XCTAssertEqual(tapped.maxY - tapped.minY + 1, 250)
    XCTAssertEqual(tapped.displayed.midX, point.x, accuracy: 1.0 / 540)
    XCTAssertEqual(tapped.displayed.midY, point.y, accuracy: 1.0 / 960)
    let a = Pixel(0.55, 0.60)
    let b = Pixel(0.85, 0.77)
    let box = PortraitZone.drawing(from: b, to: a)
    XCTAssertEqual(box, PortraitZone.drawing(from: a, to: b))
    XCTAssertEqual(box.displayed.midX, (a.x + b.x) / 2, accuracy: 1.0 / 540)
    XCTAssertEqual(box.displayed.midY, (a.y + b.y) / 2, accuracy: 1.0 / 960)
    XCTAssertEqual(box.displayed.width * 540, 163, accuracy: 1e-6)
    XCTAssertEqual(box.displayed.height * 960, 163, accuracy: 1e-6)
    XCTAssertFalse(box.contains(FullSwingViewpoint.trailArm.rawPoint(Pixel(0.30, 0.65))))
    XCTAssertEqual(
      try JSONDecoder().decode(PortraitZone.self, from: JSONEncoder().encode(box)), box)
  }

  func testPortraitZoneUsesImagePixelsAndKeepsFullSizeAtEdges() {
    for (start, end, side) in [
      (Pixel(0, 0), Pixel(0, 0), 250),
      (Pixel(1, 1), Pixel(1, 1), 250),
      (Pixel(-1, 2), Pixel(-1, 2), 250),
      (Pixel(0.50, 0.50), Pixel(0.55, 0.50), 80),
      (Pixel(0.10, 0.70), Pixel(0.60, 0.70), 270),
      (Pixel(0.95, 0.50), Pixel(0.95, 0.80), 288),
      (Pixel(0, 0), Pixel(1, 1), 320),
    ] {
      let zone = PortraitZone.drawing(from: start, to: end)
      XCTAssertTrue(zone.valid)
      XCTAssertEqual(zone, PortraitZone.drawing(from: end, to: start))
      XCTAssertEqual(zone.maxX - zone.minX + 1, side)
      XCTAssertEqual(zone.maxY - zone.minY + 1, side)
      XCTAssertGreaterThanOrEqual(zone.minX, 20)
      XCTAssertGreaterThanOrEqual(zone.minY, 20)
      XCTAssertLessThan(zone.maxX, 940)
      XCTAssertLessThan(zone.maxY, 520)
    }
  }

  func testPortraitZoneKeepsLegacyRectanglesAndRejectsOversizeInput() throws {
    let old = Data(#"{"minX":580,"maxX":829,"minY":55,"maxY":130}"#.utf8)
    let zone = try JSONDecoder().decode(PortraitZone.self, from: old)
    XCTAssertTrue(zone.valid)
    XCTAssertEqual(zone.displayed.width * 540, 76, accuracy: 1e-6)
    XCTAssertEqual(zone.displayed.height * 960, 250, accuracy: 1e-6)
    XCTAssertFalse(PortraitZone(minX: 580, maxX: 830, minY: 55, maxY: 130).valid)
    XCTAssertFalse(PortraitZone(minX: 580, maxX: 900, minY: 55, maxY: 375).valid)
    XCTAssertFalse(PortraitZone(minX: 0, maxX: 90, minY: 10, maxY: 220).valid)
  }

  func testPhysicalMountAndPreviewAxes() {
    XCTAssertEqual(FullSwingMount(up: V3(-0.99, 0.10, 0)), .portrait)
    XCTAssertEqual(FullSwingMount(up: V3(0.12, 0.97, -0.16)), .landscape)
    XCTAssertNil(FullSwingMount(up: .zero))
    XCTAssertNil(FullSwingMount(up: V3(0, -1, 0)))
    XCTAssertNil(FullSwingMount(up: V3(-0.71, 0.71, 0)))
    let raw = CGRect(x: 0, y: 0, width: 1920, height: 1080)
    let turn = FullSwingMount.portrait.transform(height: 1080)
    XCTAssertEqual(raw.applying(turn), CGRect(x: 0, y: 0, width: 1080, height: 1920))
    XCTAssertEqual(CGPoint(x: 100, y: 300).applying(turn), CGPoint(x: 780, y: 100))
    XCTAssertEqual(FullSwingMount.landscape.transform(height: 1080), .identity)
  }

  func testActualCadenceCountsMissingIntervals() throws {
    let clock = try FullSwingClock(
      times: [1, 1 + 1.0 / 240, 1 + 3.0 / 240, 1 + 4.0 / 240], requestedFPS: 240)
    XCTAssertEqual(clock.measuredFPS, 180, accuracy: 0.001)
    XCTAssertEqual(clock.seconds.first, 0)
    XCTAssertEqual(clock.gapCount, 1)
    XCTAssertThrowsError(try FullSwingClock(times: [1], requestedFPS: 240))
    XCTAssertThrowsError(try FullSwingClock(times: [0, 0], requestedFPS: 240))
    XCTAssertThrowsError(try FullSwingClock(times: [1, 0.95], requestedFPS: 240))
  }

  func testCaptureWriterPreservesOrientationAndTimestamps() async throws {
    for mount in [FullSwingMount.portrait, .landscape] {
      let url = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString + ".mov")
      defer { try? FileManager.default.removeItem(at: url) }
      let capture = CaptureInfo(
        fps: 120, width: 320, height: 180, exposure: 0.001, iso: 400, camera: "test", demo: true)
      let r = try Camera.Recording(url: url, format: capture, mount: mount) { _ in }
      r.writer.startSession(atSourceTime: .zero)
      var pixel: CVPixelBuffer?
      XCTAssertEqual(
        CVPixelBufferCreate(
          nil, capture.width, capture.height, kCVPixelFormatType_32BGRA,
          [kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any]] as CFDictionary, &pixel),
        kCVReturnSuccess)
      let frame = try XCTUnwrap(pixel)
      var format: CMVideoFormatDescription?
      XCTAssertEqual(
        CMVideoFormatDescriptionCreateForImageBuffer(
          allocator: nil, imageBuffer: frame, formatDescriptionOut: &format), noErr)
      for i in [0, 1, 2, 4, 5] {
        var sample: CMSampleBuffer?
        var time = CMSampleTimingInfo(
          duration: CMTime(value: 1, timescale: 120),
          presentationTimeStamp: CMTime(value: Int64(i), timescale: 120), decodeTimeStamp: .invalid)
        XCTAssertEqual(
          CMSampleBufferCreateReadyWithImageBuffer(
            allocator: nil, imageBuffer: frame,
            formatDescription: try XCTUnwrap(format), sampleTiming: &time, sampleBufferOut: &sample),
          noErr)
        for _ in 0..<100 where !r.input.isReadyForMoreMediaData {
          try await Task.sleep(for: .milliseconds(5))
        }
        XCTAssertTrue(r.input.append(try XCTUnwrap(sample)))
      }
      r.input.markAsFinished()
      await r.writer.finishWriting()
      XCTAssertEqual(r.writer.status, .completed, r.writer.error?.localizedDescription ?? "")
      let clock = try await FullSwingClock.read(url, mount: mount, capture: capture)
      XCTAssertEqual(clock.seconds.count, 5)
      XCTAssertEqual(clock.gapCount, 1)
      XCTAssertEqual(clock.measuredFPS, 96, accuracy: 0.01)
    }
  }
  func testTrailArmProjectionAndMountRejection() throws {
    let ball = Pixel(0.5 + 600 * 0.48 / 2.5 / 540, 0.5 + 600 * (0.9 - radius) / 2.5 / 960)
    let target = Pixel(0.5 + 600 * 0.48 / 3.0 / 540, 0.5 + 600 * 0.9 / 3.0 / 960)
    func solve(_ marks: [Pixel], up: V3 = V3(-1, 0, 0)) throws -> FullSwingAlignment {
      try FullSwingAlignment(
        viewpoint: .trailArm, marks: marks, up: up, focal: 600, lensCM: 90, teeMM: 0)
    }
    let fix = try solve([ball, target])
    XCTAssertEqual(fix.angleDegrees, FullSwingViewpoint.trailArm.angle, accuracy: 0.001)
    XCTAssertEqual(fix.radiusMeters, hypot(2.5, 0.48), accuracy: 0.001)
    XCTAssertEqual(fix.targetRaw.y, 173.5, accuracy: 0.001)
    XCTAssertThrowsError(try solve([ball, target], up: V3(0, 1, 0)))
    XCTAssertThrowsError(try solve([ball, ball]))
    XCTAssertThrowsError(try solve([ball, Pixel(0.1, 0.4)]))
    XCTAssertThrowsError(try solve([ball, Pixel(1.01, 0.88)]))
  }

  func testHorizontalGroundProjection() throws {
    let angle = 18.0 * Double.pi / 180
    let depth = 2.5 + 0.6 * cos(angle)
    let ball = Pixel(0.5, 0.5 + 600 * (0.89 - radius - 0.02) / 2.5 / 540)
    let target = Pixel(0.5 + 600 * 0.6 * sin(angle) / depth / 960, 0.5 + 600 * 0.89 / depth / 540)
    let fix = try FullSwingAlignment(
      viewpoint: .rear, marks: [ball, target], up: V3(0, 1, 0),
      focal: 600, lensCM: 89, teeMM: 20)
    XCTAssertEqual(fix.angleDegrees, 18, accuracy: 0.001)
    XCTAssertEqual(fix.radiusMeters, 2.5, accuracy: 0.001)
  }
}

extension FullSwingTests {
  func testReplacementBallKeepsGroundAimWithPitchAndTee() throws {
    let pitch = 3.0 * Double.pi / 180
    let up = V3(-cos(pitch), 0, -sin(pitch))
    let f = 680.0
    func raw(_ across: Double, _ depth: Double, _ level: Double) -> Pixel {
      let drop = 0.9 - level
      let scale = f / (depth * cos(pitch) + drop * sin(pitch))
      return Pixel(
        479.5 + scale * (drop * cos(pitch) - depth * sin(pitch)), 269.5 + scale * across)
    }
    func display(_ p: Pixel) -> Pixel { Pixel(1 - (p.y + 0.5) / 540, (p.x + 0.5) / 960) }
    for tee in [0, 35] {
      let level = radius + Double(tee) / 1000
      let original = try FullSwingAlignment(
        viewpoint: .trailArm,
        marks: [display(raw(0.48, 2.5, level)), display(raw(0.49, 3.1, 0))],
        up: up, focal: f, lensCM: 90, teeMM: tee)
      let replacement = raw(0.505, 2.46, level)
      let shifted = try original.translatedBall(
        to: replacement, up: up, focal: f, lensCM: 90, teeMM: tee)
      XCTAssertEqual(shifted.ballRaw.distance(replacement), 0, accuracy: 1e-8)
      XCTAssertEqual(shifted.targetRaw.distance(raw(0.515, 3.06, 0)), 0, accuracy: 1e-8)
      for invalid in [Pixel(20, 280), Pixel(700, -2), Pixel(.nan, 280)] {
        XCTAssertThrowsError(
          try original.translatedBall(to: invalid, up: up, focal: f, lensCM: 90, teeMM: tee))
      }
    }
  }
}
