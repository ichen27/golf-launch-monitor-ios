import AVFoundation
import XCTest
import simd

@testable import SwingScope

final class FlightTests: XCTestCase {
  func testRecoverPose() throws {
    var setup = try Assets.replay()
    let p = try setup.solve()
    XCTAssertEqual(simd_dot(p.up, p.forward), 0, accuracy: 1e-6)
    XCTAssertEqual(simd_dot(p.center, p.up), -(0.65 - 0.023335), accuracy: 1e-6)
    XCTAssertEqual(
      atan2(-simd_dot(p.center, p.right), simd_dot(p.center, p.forward)) * 180 / .pi, 37,
      accuracy: 0.01)
    XCTAssertLessThan(p.sensitivity, 2)
    setup.target = Pixel(500, 10)
    XCTAssertThrowsError(try setup.solve())
    setup.up = .zero
    XCTAssertThrowsError(try setup.solve())
  }
  func testMotionAndMiss() throws {
    let c = try Assets.replay()
    let p = try c.solve()
    let still = Detection(pixel: c.ball, diameter: 14, time: 0, probability: 1)
    var t = Tracker(rest: c.ball)
    for i in 0..<20 { t.observe([still], at: Double(i) / 240) }
    XCTAssertNil(Estimator.fit(t.best, c))
    for i in [1, 2, 4, 5, 6, 7, 8, 9] {
      let dt = Double(i) / 240
      let v = p.forward * 42 + p.right * 2 + p.up * 11
      let pos =
        p.center + v * (dt / (1 + 0.0025 * simd_length(v) * dt)) - p.up * (4.903325 * dt * dt)
      let time = 0.1 + dt
      t.observe(
        [
          Detection(
            pixel: c.project(pos), diameter: 2 * radius * c.focal / pos.z, time: time,
            probability: 0.99)
        ], at: time)
    }
    let result = try XCTUnwrap(Estimator.fit(t.best, c))
    XCTAssertEqual(result.mph, sqrt(42 * 42 + 2 * 2 + 11 * 11) / 0.44704, accuracy: 0.2)
    XCTAssertEqual(result.impactSeconds, 0.1, accuracy: 0.0001)
    XCTAssertEqual(result.direction, atan2(2.0, 42.0) * 180 / Double.pi, accuracy: 0.1)
  }
  func testReplay() async throws {
    let c = try Assets.replay()
    let analysis = try await Analyzer.analyze(Assets.file("Replay.mov"), calibration: c)
    XCTAssertGreaterThan(analysis.times.count, 20)
    if Assets.hasDetector {
      let launch = try XCTUnwrap(
        analysis.launch, "\(analysis.status) tracked \(analysis.track.count)")
      XCTAssertEqual(launch.mph, 81.19, accuracy: 3)
      XCTAssertEqual(launch.elevation, 20.15, accuracy: 1.5)
      XCTAssertEqual(launch.direction, 5.46, accuracy: 1.5)
    } else {
      XCTAssertNil(analysis.launch)
    }
  }
  func testIndoorAndMiss() async throws {
    let drive = try await Analyzer.analyze(
      Assets.file("Drive/Replay.mov"), calibration: Assets.replay("Drive/"))
    let practice = try await Analyzer.analyze(
      Assets.file("Practice/Replay.mov"), calibration: Assets.replay("Practice/"))
    XCTAssertNil(practice.launch)
    if Assets.hasDetector {
      let result = try XCTUnwrap(drive.launch, "Tracked \(drive.track.count)")
      XCTAssertEqual(result.mph, 116.14, accuracy: 3.0)
      XCTAssertEqual(result.elevation, 8.26, accuracy: 1.5)
      XCTAssertEqual(result.direction, -9.11, accuracy: 1.5)
    }
  }
  func testRecorderRoundTrip() async throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(
      UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: url) }
    let source = AVURLAsset(url: Assets.file("Replay.mov"))
    let tracks = try await source.loadTracks(withMediaType: .video)
    let track = try XCTUnwrap(tracks.first)
    let reader = try AVAssetReader(asset: source)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    reader.add(output)
    XCTAssertTrue(reader.startReading())
    let format = CaptureInfo(
      fps: 240, width: 960, height: 540, exposure: 0, iso: 0, camera: "Fixture", demo: true)
    let recording = try Camera.Recording(url: url, format: format, done: { _ in })
    recording.writer.startSession(atSourceTime: .zero)
    var count = 0
    while let sample = output.copyNextSampleBuffer() {
      for _ in 0..<100 where !recording.input.isReadyForMoreMediaData {
        try await Task.sleep(for: .milliseconds(5))
      }
      guard recording.input.append(sample) else {
        throw recording.writer.error ?? Issue("Frame dropped")
      }
      count += 1
    }
    recording.input.markAsFinished()
    await recording.writer.finishWriting()
    XCTAssertEqual(recording.writer.status, .completed)
    let result = try await Analyzer.analyze(url, calibration: Assets.replay())
    XCTAssertEqual(result.times.count, count)
    XCTAssertEqual(result.times[1] - result.times[0], 1.0 / 240, accuracy: 0.00002)
  }

  func testReference() {
    var r = Reference()
    r.direction = "-2.5"
    XCTAssertTrue(r.valid)
    r.speed = "invalid"
    XCTAssertFalse(r.valid)
  }
}
