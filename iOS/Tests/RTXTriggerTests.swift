import Foundation
import XCTest

@testable import SwingScope

final class RTXTriggerTests: XCTestCase {
  private func bytes<T>(_ value: T) -> Data { withUnsafeBytes(of: value) { Data($0) } }
  private func forest(feature: Int32 = 22, camera: UInt32 = 0, right: Int32 = 2) -> Data {
    var data = Data("RTG1".utf8)
    for item in [camera, 429, 48, 144] { data += bytes(item.littleEndian) }
    data += bytes(0.7.bitPattern.littleEndian)
    for i in 0..<48 {
      data += bytes(feature.littleEndian)
      data += bytes((Int32(i * 3) + right).littleEndian)
      data += bytes(0.5.bitPattern.littleEndian)
      for score in [0.0, 1.0] {
        data += Data(repeating: 255, count: 8)
        data += bytes(score.bitPattern.littleEndian)
      }
    }
    return data
  }

  func testModelLayoutAndStreamReset() throws {
    let model = forest()
    let trigger = try RTXTrigger(model: model, view: "behind")
    XCTAssertThrowsError(try RTXTrigger(model: model, view: "trail"))
    XCTAssertThrowsError(try RTXTrigger(model: model, view: "behind", single: true))
    XCTAssertThrowsError(try RTXTrigger(model: forest(feature: 429), view: "behind"))
    XCTAssertThrowsError(try RTXTrigger(model: forest(right: 1), view: "behind"))
    XCTAssertThrowsError(try RTXTrigger(model: model.dropLast(), view: "behind"))
    let dark = [UInt8](repeating: 0, count: 192 * 192 * 3)
    let light = [UInt8](repeating: 255, count: dark.count)
    var alerts: [Int] = []
    for i in 0..<42 {
      if trigger.update(rgb: i % 2 == 0 ? dark : light) { alerts.append(i) }
    }
    XCTAssertEqual(alerts, [1, 39])
    XCTAssertFalse(trigger.update(rgb: []))
    XCTAssertEqual(trigger.probability, 0)
    XCTAssertFalse(trigger.update(rgb: light))
    XCTAssertTrue(trigger.update(rgb: dark))
    trigger.reset()
    XCTAssertFalse(trigger.update(rgb: light))
  }

  func testLagAndRepeatedFirstObservation() throws {
    let dark = [UInt8](repeating: 0, count: 192 * 192 * 3)
    let bright = [UInt8](repeating: 255, count: dark.count)
    // Feature 319 is the region-wide motion 16 frames ago.
    let trigger = try RTXTrigger(model: forest(feature: 9 * 33 + 22), view: "behind")
    XCTAssertFalse(trigger.update(rgb: dark))
    for _ in 1...16 { XCTAssertFalse(trigger.update(rgb: bright)) }
    XCTAssertTrue(trigger.update(rgb: bright))
    trigger.reset()
    for _ in 0...17 { XCTAssertFalse(trigger.update(rgb: dark)) }
  }

  func testLiveCameraRequiresContiguousHistoryAndBoundsTiming() throws {
    let cue = RTXLiveCue(model: try RTXTrigger(model: forest(), view: "behind"))
    let dark = [UInt8](repeating: 0, count: 192 * 192 * 3)
    let bright = [UInt8](repeating: 255, count: dark.count)
    let tick = 1.0 / 240
    for i in 0..<16 {
      XCTAssertFalse(cue.observe(at: Double(i) * tick, x: 350, y: 280) { dark })
    }
    XCTAssertTrue(cue.observe(at: 16 * tick, x: 350, y: 280) { bright })
    XCTAssertEqual(cue.alert, 16 * tick)
    XCTAssertEqual(cue.confirmedHint(departure: 13 * tick), 13 * tick)
    XCTAssertEqual(cue.confirmedHint(departure: 9 * tick), 11 * tick, accuracy: 1e-10)
    XCTAssertEqual(cue.confirmedHint(departure: 9 * tick, cover: 0.07), 9 * tick)
    XCTAssertEqual(cue.confirmedHint(departure: 3 * tick), 3 * tick)
    XCTAssertEqual(cue.confirmedHint(departure: 18 * tick), 18 * tick)
    XCTAssertFalse(cue.observe(at: 18 * tick, x: 350, y: 280) { dark })
    XCTAssertNil(cue.alert)
    for i in 19..<35 { cue.observe(at: Double(i) * tick, x: 350, y: 280) { dark } }
    XCTAssertFalse(cue.observe(at: 35 * tick, x: 356, y: 280) { bright })
    XCTAssertFalse(cue.observe(at: 36 * tick, x: 356, y: 280) { dark })
    XCTAssertFalse(cue.observe(at: 37 * tick, x: 356, y: 280) { nil })
    XCTAssertNil(cue.alert)
  }

  func testStationaryAnchorAndRegistration() throws {
    let empty = [UInt8](repeating: 0, count: 192 * 192 * 3)
    var seated = empty
    for y in 99...111 {
      for x in 80...92 {
        let p = 3 * (192 * y + x)
        for channel in 0..<3 { seated[p + channel] = 255 }
      }
    }
    let mark = try XCTUnwrap(RTXTrigger.locate(seated))
    XCTAssertEqual(mark.x, 86)
    XCTAssertEqual(mark.y, 105)
    XCTAssertEqual(mark.radius, 6)
    XCTAssertNil(RTXTrigger.locate([]))

    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let folder = directory.appendingPathComponent("temporal")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    var model = Data("RTR1".utf8)
    model += bytes(UInt32(2).littleEndian)
    var values = [Double](repeating: 0, count: 125)
    values[0] = 0.7
    for i in 42..<83 { values[i] = 1 }
    values[83] = -4
    values[84 + 36] = 8
    for x in values { model += bytes(x.bitPattern.littleEndian) }
    let url = folder.appendingPathComponent("lead-register.bin")
    try model.write(to: url)
    let registration = try RTXRegistration(directory: directory, view: "lead")
    var pass = [[UInt8]](repeating: seated, count: 16)
    XCTAssertLessThan(try XCTUnwrap(registration.probability(pass: pass)), registration.threshold)
    pass[8] = empty
    pass[9] = empty
    XCTAssertLessThan(try XCTUnwrap(registration.probability(pass: pass)), registration.threshold)
    pass[10] = empty
    XCTAssertGreaterThan(
      try XCTUnwrap(registration.probability(pass: pass)), registration.threshold)
    pass[10] = []
    XCTAssertNil(registration.probability(pass: pass))
    XCTAssertNil(registration.probability(pass: []))
    try model.dropLast().write(to: url)
    XCTAssertThrowsError(try RTXRegistration(directory: directory, view: "lead"))
  }
}

final class RTXLeadCaptureTests: XCTestCase {
  private let pitch = 976

  private func frame(ballX: Int?) -> [UInt8] {
    var data = [UInt8](repeating: 255, count: pitch * 540)
    for y in 0..<540 {
      for x in 0..<960 {
        let background = Double(65 + (7 * x + 13 * y) % 17)
        let level = ballX.map { min(1, max(0, 9 - hypot(Double(x - $0), Double(y - 270)))) } ?? 0
        data[y * pitch + x] = UInt8((background * (1 - level) + 224 * level).rounded())
      }
    }
    return data
  }

  func testLeadCropRejectsOutOfBoundsAndKeepsForwardPixels() {
    let image = frame(ballX: 350)
    image.withUnsafeBufferPointer { plane in
      let pointer = plane.baseAddress!
      XCTAssertNil(StrikeProcessor.leadCrop(pointer, stride: pitch, x: .nan, y: 220))
      XCTAssertNil(StrikeProcessor.leadCrop(pointer, stride: pitch, x: 95, y: 220))
      XCTAssertNil(StrikeProcessor.leadCrop(pointer, stride: pitch, x: 350, y: 445))
      XCTAssertNil(StrikeProcessor.leadCrop(pointer, stride: pitch, x: 864, y: 220, direction: -1))
      let crop = StrikeProcessor.leadCrop(pointer, stride: pitch, x: 350, y: 270)
      XCTAssertEqual(crop?.first, image[174 * pitch + 254])
      XCTAssertEqual(crop?.last, image[365 * pitch + 445])
    }
  }

  func testLeadRespectsCameraCadenceAndUsesMeasuredAnchor() throws {
    let ball = frame(ballX: 334)
    var images = 0
    var resets = 0
    let trigger = StrikeProcessor.LeadTrigger(
      update: { pixels in
        images += 1
        if images == 1 {
          XCTAssertEqual(pixels.count, 192 * 192 * 3)
          // A leftward shot is normalized by sampling the right side first.
          for (x, y) in [(0, 0), (96, 96), (191, 191)] {
            let k = 3 * (y * 192 + x)
            XCTAssertEqual(
              Array(pixels[k..<k + 3]),
              [UInt8](repeating: ball[(174 + y) * self.pitch + 430 - x], count: 3))
          }
        }
        return true
      }, reset: { resets += 1 })
    let processor = StrikeProcessor(leadTrigger: trigger)
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: -1)
    ball.withUnsafeBufferPointer { data in
      var t = 0.0
      for fps in [120.0, 240.0, 120.0] {
        let before = images
        for _ in 0..<45 {
          t += 1 / fps
          let result = processor.observe(
            luma: data.baseAddress!, width: 960, height: 540, stride: pitch,
            time: t, fov: 65, tilt: 58, roll: 0, aim: aim, revision: 0)
          XCTAssertNil(result?.burst)
        }
        if fps == 240 {
          XCTAssertGreaterThan(images, before)
        } else {
          XCTAssertEqual(images, before)
        }
      }
    }
    XCTAssertEqual(resets, 1)
    XCTAssertFalse(processor.collectingFlight)
  }

  func testTemporalSearchNeedsIndependentOutwardEvidence() throws {
    let ball = frame(ballX: 334)
    let mat = frame(ballX: nil)
    let flight = [frame(ballX: 390), frame(ballX: 447), frame(ballX: 502)]
    for count in [0, 1, 3] {
      let tracker = StrikeTracker(seedX: 320, seedY: 270, direction: 1)
      var results = [[StrikeSample]]()
      for tick in 0...52 {
        let image = tick <= 22 ? ball : (28..<(28 + count)).contains(tick) ? flight[tick - 28] : mat
        let result = image.withUnsafeBufferPointer { data in
          tracker.process(
            luma: data.baseAddress!, width: 960, height: 540, stride: pitch,
            time: Double(tick) / 240, leadCue: tick == 26)
        }
        if let result {
          results.append(result)
          if count >= 2 {
            XCTAssertEqual(tracker.confirmedLeadCue, 26.0 / 240)
          } else {
            XCTAssertNil(tracker.confirmedLeadCue)
          }
        }
      }
      XCTAssertEqual(results.count, 1)
      XCTAssertEqual(results.first?.count, count == 3 ? 4 : 1)
      XCTAssertEqual(results.first?.first?.time, 22.0 / 240)
      if count == 3 {
        XCTAssertEqual(results.first?[1].time, 28.0 / 240)
      }
    }
  }
}

final class RTXLeadRefinementTests: XCTestCase {
  func testRegisteredDisksMustImproveMeasuredLaunchInBothDirections() throws {
    // 42 m/s pinhole projection at 17°, f = 800 px, with 3 ms row readout.
    let track: [(Double, Double, Double)] = [
      (319.5, 269.5, 17.23618), (356.23901, 263.22858, 17.38405),
      (421.76702, 252.07304, 17.68805), (490.20446, 240.46123, 18.06623),
      (561.73050, 228.36526, 18.53317), (636.53895, 215.75494, 19.10325),
      (714.83976, 202.59759, 19.78972),
    ]
    let frame = Data(repeating: 50, count: 960 * 540)
    let frames = (-18...10).map {
      StrikeCapture.Frame(time: Double($0) / 240, pixels: frame, exposure: 1 / 6000)
    }
    for direction in [1.0, -1.0] {
      let samples = track.enumerated().map { i, p in
        StrikeSample(
          x: 479.5 + direction * (p.0 - 479.5 + (i == 1 ? 0.7 : 0)), y: p.1,
          diameter: p.2 + (i == 1 ? 0.5 : 0), time: Double(i) / 240)
      }
      let burst = StrikeCapture(
        frames: frames, samples: samples, width: 960, height: 540,
        fov: 2 * atan(0.6) * 180 / .pi, tilt: 58, roll: 0, direction: direction)
      let raw = try XCTUnwrap(burst.launch)
      func evidence(
        x: Double = 132.23901, delay: Double = 0, error: Double = 1,
        sigma: Double = 0.2, confidence: Double = 0.91
      ) -> StrikeBallML.LeadEvidence {
        .init(
          address: SIMD3(direction < 0 ? 96.5 : 95.5, 95.5, 17.068), confidence: 0.93,
          airborne: [
            .init(
              seconds: samples[1].time - raw.impactSeconds + delay, x: x + (direction < 0 ? 1 : 0),
              y: 89.22858, diameter: 17.28213, confidence: confidence, jointError: error,
              sigma: SIMD3(repeating: sigma))
          ])
      }
      let corrected = try XCTUnwrap(
        StrikeBallML.refineLead(burst, evidence: evidence(), original: raw))
      XCTAssertEqual(corrected.samples[0].diameter, samples[0].diameter)
      XCTAssertEqual(
        corrected.samples[1].x, 479.5 + direction * (356.23901 - 479.5), accuracy: 1e-5)
      XCTAssertEqual(corrected.samples[1].diameter, 17.38405, accuracy: 1e-4)
      XCTAssertEqual(corrected.samples.map(\.time), samples.map(\.time))
      XCTAssertLessThan(try XCTUnwrap(corrected.launch).medianPixelError, raw.medianPixelError)
      let attempt = StrikeAttempt(burst, leadEvidence: evidence())
      XCTAssertTrue(attempt.leadRefined)
      XCTAssertEqual(attempt.ballRefinements, 1)
      XCTAssertEqual(attempt.burst.samples[1].x, samples[1].x)
      for weak in [
        evidence(x: 135), evidence(delay: 0.001), evidence(error: 4), evidence(sigma: 2),
        evidence(confidence: 0.6), evidence(x: 133.5),
      ] {
        XCTAssertNil(StrikeBallML.refineLead(burst, evidence: weak, original: raw))
      }
    }
  }
}
