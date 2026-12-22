import AVFoundation
import XCTest

@preconcurrency @testable import SwingScope

final class CameraLabWriterTests: XCTestCase {
  private let queue = DispatchQueue(label: "lab.writer.test")
  private let main = LabStream(lens: .main, width: 320, height: 180, fps: 60, fieldOfView: 70)
  private let wide = LabStream(lens: .ultraWide, width: 320, height: 180, fps: 60, fieldOfView: 106)

  private func sample(_ tick: Int64) throws -> CMSampleBuffer {
    var buffer: CVPixelBuffer?
    let options = [kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any]] as CFDictionary
    XCTAssertEqual(CVPixelBufferCreate(nil, main.width, main.height,
      kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, options, &buffer), kCVReturnSuccess)
    let image = try XCTUnwrap(buffer)
    var hint: CMVideoFormatDescription?
    XCTAssertEqual(CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil,
      imageBuffer: image, formatDescriptionOut: &hint), noErr)
    let format = try XCTUnwrap(hint)
    var timing = CMSampleTimingInfo(duration: CMTime(value: 1000, timescale: 60000),
      presentationTimeStamp: CMTime(value: tick, timescale: 60000), decodeTimeStamp: .invalid)
    var sample: CMSampleBuffer?
    XCTAssertEqual(CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: image,
      formatDescription: format, sampleTiming: &timing, sampleBufferOut: &sample), noErr)
    return try XCTUnwrap(sample)
  }

  private func finish(_ writer: CameraLabWriter) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      queue.async { writer.finish { continuation.resume(with: $0) } }
    }
  }

  private func report(_ directory: URL) throws -> CameraLabWriter.Report {
    try JSONDecoder().decode(CameraLabWriter.Report.self,
      from: Data(contentsOf: directory.appendingPathComponent("capture.json")))
  }

  func testRefusesAnExistingTakeOrDuplicateLens() throws {
    let directory = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: directory) }
    XCTAssertThrowsError(try CameraLabWriter(directory: directory, streams: [main, main],
      portrait: false, queue: queue))
    let url = directory.appendingPathComponent("main.mov")
    let original = Data("prior take".utf8)
    try original.write(to: url)
    XCTAssertThrowsError(try CameraLabWriter(directory: directory, streams: [main],
      portrait: false, queue: queue))
    XCTAssertEqual(try Data(contentsOf: url), original)
  }

  func testTwoMoviesKeepIndependentCaptureClocksAndDisplayTransform() async throws {
    let directory = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let writer = try CameraLabWriter(directory: directory, streams: [main, wide],
      portrait: true, queue: queue)
    // Start at ten seconds, offset the second camera by 3 ms and omit
    // the middle frame from Main. Neither clock should be compressed.
    for i: Int64 in 0..<3 {
      let ts = 600_000 + i * 1_000
      try queue.sync {
        if i == 1 { writer.drop(.main) }
        else { try writer.append(sample(ts), lens: .main) }
        try writer.append(sample(ts + 180), lens: .ultraWide)
      }
      try await Task.sleep(for: .milliseconds(20))
    }
    try await finish(writer)
    let summary = try report(directory)
    XCTAssertNil(summary.failure)
    XCTAssertTrue(summary.portrait)
    XCTAssertEqual(summary.streams.map(\.stream), [main, wide])
    XCTAssertEqual(summary.streams.map(\.cameraDrops), [1, 0])
    XCTAssertEqual(summary.streams.map(\.frames), [2, 3])
    let first = try XCTUnwrap(summary.streams.first)
    let second = try XCTUnwrap(summary.streams.last)
    XCTAssertEqual(try XCTUnwrap(first.fps), 30, accuracy: 0.001)
    XCTAssertEqual(try XCTUnwrap(second.fps), 60, accuracy: 0.001)
    XCTAssertEqual(try XCTUnwrap(second.offsetSeconds), 0.003, accuracy: 0.000001)
    let csv = try String(contentsOf: directory.appendingPathComponent(first.timestamps), encoding: .utf8)
    XCTAssertTrue(csv.contains("1,602000,60000,1000,60000,written"))
    for track in summary.streams {
      XCTAssertGreaterThan(track.bytes, 0)
      let asset = AVURLAsset(url: directory.appendingPathComponent(try XCTUnwrap(track.movie)))
      let video = try await asset.loadTracks(withMediaType: .video)
      let audio = try await asset.loadTracks(withMediaType: .audio)
      XCTAssertEqual(video.count, 1)
      XCTAssertTrue(audio.isEmpty)
      let transform = try await XCTUnwrap(video.first).load(.preferredTransform)
      XCTAssertEqual(transform, FullSwingMount.portrait.transform(height: main.height))
    }
  }

  func testMissingSecondStreamDoesNotEraseFirstMovie() async throws {
    let directory = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let writer = try CameraLabWriter(directory: directory, streams: [main, wide],
      portrait: false, queue: queue)
    try queue.sync { try writer.append(sample(60_000), lens: .main) }
    do {
      try await finish(writer)
      XCTFail("Expected a missing stream to fail the take.")
    } catch {
      let summary = try report(directory)
      XCTAssertNotNil(summary.failure)
      XCTAssertEqual(summary.streams.first?.movie, "main.mov")
      XCTAssertTrue(FileManager.default.fileExists(atPath: directory.appendingPathComponent("main.mov").path))
      XCTAssertNil(summary.streams.last?.movie)
      XCTAssertNotNil(summary.streams.last?.failure)
    }
  }
}
