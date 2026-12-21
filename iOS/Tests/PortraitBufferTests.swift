import AVFoundation
import XCTest

@testable import SwingScope

final class PortraitBufferTests: XCTestCase {
  private let format = CaptureInfo(
    fps: 120, width: 320, height: 180, exposure: 0.001, iso: 200, camera: "test", demo: true)

  private func frameMaker(_ pixelFormat: OSType = kCVPixelFormatType_32BGRA) throws
    -> (Int) throws -> CMSampleBuffer
  {
    var pixel: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(
        nil, format.width, format.height, pixelFormat,
        [kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any]] as CFDictionary, &pixel),
      kCVReturnSuccess)
    let image = try XCTUnwrap(pixel)
    var hint: CMVideoFormatDescription?
    XCTAssertEqual(
      CMVideoFormatDescriptionCreateForImageBuffer(
        allocator: nil, imageBuffer: image, formatDescriptionOut: &hint), noErr)
    let description = try XCTUnwrap(hint)
    let scale = Int32(format.fps)
    return { index in
      var sample: CMSampleBuffer?
      var timing = CMSampleTimingInfo(
        duration: CMTime(value: 1, timescale: scale),
        presentationTimeStamp: CMTime(value: Int64(12000 + index), timescale: scale),
        decodeTimeStamp: .invalid)
      XCTAssertEqual(
        CMSampleBufferCreateReadyWithImageBuffer(
          allocator: nil, imageBuffer: image, formatDescription: description,
          sampleTiming: &timing, sampleBufferOut: &sample), noErr)
      return try XCTUnwrap(sample)
    }
  }

  func testContinuousMovieSpansTimerAndBufferLimitsWithoutAnImpact() async throws {
    let url = URL.temporaryDirectory.appending(path: UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: url) }
    let sample = try frameMaker()
    let final = expectation(description: "Last frame delivered before completion")
    var latest = RecordingTiming()
    let r = try Camera.Recording(
      url: url, format: format, mount: .portrait, progress: { latest = $0 }
    ) { error in
      XCTAssertNil(error)
      XCTAssertEqual(latest.frames, 1500)
      XCTAssertEqual(latest.elapsed, "00:00:12")
      XCTAssertEqual(latest.gaps, 1)
      final.fulfill()
    }
    // Start with a non-zero camera clock and omit one frame just after ten seconds.
    for i in 0...1500 where i != 1210 {
      for _ in 0..<200 where !r.input.isReadyForMoreMediaData {
        try await Task.sleep(for: .milliseconds(3))
      }
      XCTAssertTrue(r.append(try sample(i)))
    }
    r.input.markAsFinished()
    await r.writer.finishWriting()
    XCTAssertEqual(r.writer.status, .completed, r.writer.error?.localizedDescription ?? "")
    r.complete(r.writer.error?.localizedDescription)
    await fulfillment(of: [final], timeout: 5)
    let clock = try await FullSwingClock.read(url, mount: .portrait, capture: format)
    XCTAssertEqual(clock.seconds.count, 1500)
    XCTAssertEqual(clock.gapCount, 1)
    XCTAssertEqual(try XCTUnwrap(clock.seconds.last), 12.5, accuracy: 0.001)
  }

  func testConsecutivePortraitTakesAndEarlyStop() async throws {
    let dir = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: dir) }
    let sample = try frameMaker()
    let ring = try PortraitBuffer(fps: format.fps) { XCTFail($0) }
    let saved = expectation(description: "Three independent clocks")
    saved.expectedFulfillmentCount = 3
    saved.assertForOverFulfill = true
    let impacts = [300, 390, 810]
    func path(_ index: Int) -> URL { dir.appendingPathComponent("\(index).mov") }
    // An omitted camera frame belongs to both overlapping takes. A third
    // trigger occurs after the history has rolled over, just before disarm.
    for i in 0...840 where i != 260 {
      ring.append(try sample(i))
      if impacts.contains(i - 8) {
        let index = i - 8
        ring.save(to: path(index), impact: 100 + Double(index) / 120) { result in
          defer { saved.fulfill() }
          switch result {
          case .success(let offset):
            XCTAssertGreaterThanOrEqual(offset, 2 - 0.0001)
            XCTAssertLessThan(offset, 2.26)
          case .failure(let error): XCTFail(error.localizedDescription)
          }
        }
      }
      try await Task.sleep(for: .milliseconds(2))
    }
    ring.stop()
    ring.stop()
    await fulfillment(of: [saved], timeout: 10)
    for index in impacts {
      let url = path(index)
      let clock = try await FullSwingClock.read(url, mount: .portrait, capture: format)
      let duration = try XCTUnwrap(clock.seconds.last)
      XCTAssertEqual(clock.gapCount, index == 810 ? 0 : 1)
      let target = index == 810 ? 0.25 : 1.3
      XCTAssertGreaterThanOrEqual(duration, 2 + target - 0.001)
      XCTAssertLessThan(duration, 2.26 + target)
      let asset = AVURLAsset(url: url)
      let tracks = try await asset.loadTracks(withMediaType: .video)
      let reader = try AVAssetReader(asset: asset)
      let output = AVAssetReaderTrackOutput(
        track: try XCTUnwrap(tracks.first),
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
      reader.add(output)
      XCTAssertTrue(reader.startReading())
      var count = 0
      while let frame = output.copyNextSampleBuffer() {
        XCTAssertNotNil(frame.imageBuffer)
        count += 1
      }
      XCTAssertEqual(reader.status, .completed)
      XCTAssertEqual(count, clock.seconds.count)
    }
  }

  func testKeepRecentDoesNotDrainOrShortenAnAutomaticTake() async throws {
    let dir = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: dir) }
    let sample = try frameMaker()
    let ring = try PortraitBuffer(fps: format.fps) { XCTFail($0) }
    let recent = dir.appendingPathComponent("recent.mov")
    let swing = dir.appendingPathComponent("swing.mov")
    let copied = expectation(description: "Rolling history and independent follow-through")
    copied.expectedFulfillmentCount = 2
    copied.assertForOverFulfill = true
    // The missing frame precedes the automatic preroll. Only a full history
    // copy can contain that gap. The last part of the swing arrives after Keep.
    for i in 0...930 where i != 240 {
      ring.append(try sample(i))
      if i == 730 {
        ring.save(to: swing, impact: 106) { result in
          defer { copied.fulfill() }
          do {
            let offset = try result.get()
            XCTAssertGreaterThanOrEqual(offset, 2 - 0.0001)
            XCTAssertLessThan(offset, 2.26)
          } catch { XCTFail(error.localizedDescription) }
        }
      }
      if i == 750 {
        ring.save(to: recent, impact: nil) { result in
          defer { copied.fulfill() }
          do {
            let span = try result.get()
            XCTAssertGreaterThan(span, 5.65)
            XCTAssertLessThanOrEqual(span, 6.001)
          } catch { XCTFail(error.localizedDescription) }
        }
      }
      try await Task.sleep(for: .milliseconds(2))
    }
    await fulfillment(of: [copied], timeout: 10)
    ring.stop()
    let kept = try await FullSwingClock.read(recent, mount: .portrait, capture: format)
    XCTAssertEqual(kept.gapCount, 1)
    XCTAssertGreaterThan(try XCTUnwrap(kept.seconds.last), 5.65)
    let auto = try await FullSwingClock.read(swing, mount: .portrait, capture: format)
    XCTAssertEqual(auto.gapCount, 0)
    XCTAssertGreaterThanOrEqual(try XCTUnwrap(auto.seconds.last), 3.299)
    XCTAssertLessThan(try XCTUnwrap(auto.seconds.last), 3.56)
  }

  func testEarlyStopExportsOffTheSampleQueueAndReportsPreparationErrors() async throws {
    let dir = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: dir) }
    let movie = dir.appendingPathComponent("swing.mov")
    let rejected = dir.appendingPathComponent("rejected.mov")
    let sample = try frameMaker()
    let ring = try PortraitBuffer(fps: format.fps) { XCTFail($0) }
    let release = DispatchSemaphore(value: 0)
    let written = expectation(description: "Early stop saves the prepared movie")
    let failed = expectation(description: "Preparation failure reaches the caller once")
    failed.assertForOverFulfill = true
    for i in 0..<24 {
      ring.append(try sample(i))
      if i == 12 {
        ring.save(to: movie, impact: 100.05, prepare: {
          // A slow directory or sidecar write cannot block save, append or stop.
          guard release.wait(timeout: .now() + 3) == .success else {
            throw Issue("Storage blocked the camera queue.")
          }
          try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        }) { result in
          if case .failure(let error) = result { XCTFail(error.localizedDescription) }
          written.fulfill()
        }
        ring.save(to: rejected, impact: 100.05, prepare: {
          throw Issue("Sidecar unavailable.")
        }) { result in
          switch result {
          case .failure(let error): XCTAssertEqual(error.localizedDescription, "Sidecar unavailable.")
          case .success: XCTFail("Movie published despite preparation failure.")
          }
          failed.fulfill()
        }
      }
      try await Task.sleep(for: .milliseconds(2))
    }
    ring.stop()
    release.signal()
    await fulfillment(of: [written, failed], timeout: 10)
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: dir.path), ["swing.mov"])
    let clock = try await FullSwingClock.read(movie, mount: .portrait, capture: format)
    XCTAssertGreaterThan(try XCTUnwrap(clock.seconds.last), 0.1)
  }

  func testImpactHistoryKeepsNativeLandscapeFramesWithoutCalibrationOrAnImpact() async throws {
    let make = try frameMaker(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange)
    for position in [FullSwingClip.ImpactPosition.lead, .trail] {
      let clip = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: "PW", mount: .landscape, capture: format,
        viewpoint: nil, lensCM: nil, teeMM: nil, alignment: nil, focalPixels: 240,
        upRaw: [0, 1, 0], configuredReadoutSeconds: nil, foam: PracticeBall(grams: 7),
        impactPosition: position)
      defer { try? FileManager.default.removeItem(at: clip.folder) }
      let ring = try PortraitBuffer(fps: format.fps, mount: .landscape) { XCTFail($0) }
      for i in 0...44 {
        ring.append(try make(i))
        try await Task.sleep(for: .milliseconds(2))
      }
      let saved = expectation(description: "Short history during warmup")
      ring.store(clip, impact: nil) { result in
        if case .failure(let error) = result { XCTFail(error.localizedDescription) }
        saved.fulfill()
      }
      ring.stop()
      await fulfillment(of: [saved], timeout: 10)
      let decoder = JSONDecoder()
      decoder.dateDecodingStrategy = .millisecondsSince1970
      let copy = try decoder.decode(FullSwingClip.self, from: Data(contentsOf: clip.sidecar))
      XCTAssertEqual(copy.impactPosition, position)
      XCTAssertEqual(copy.foam, clip.foam)
      XCTAssertEqual(copy.club, clip.club)
      XCTAssertNil(copy.automatic)
      XCTAssertNil(copy.alignment)
      XCTAssertTrue(copy.manuallyKept)
      let clock = try await FullSwingClock.read(clip.movie, mount: .landscape, capture: format)
      XCTAssertEqual(clock.seconds, copy.clock?.seconds)
      XCTAssertGreaterThan(try XCTUnwrap(clock.seconds.last), 0.3)
    }
  }

  func testLeadReviewKeepsVideoOnEarlyStopWithoutCountingAShot() async throws {
    let make = try frameMaker(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange)
    let round = RoundRecord(.range)
    let date = Date()
    let owner = UUID()
    let clip = FullSwingClip(
      id: UUID(), requestedAt: date, club: "7 iron", mount: .landscape, capture: format,
      viewpoint: nil, lensCM: nil, teeMM: nil, alignment: nil, focalPixels: 240,
      upRaw: [0, 1, 0], configuredReadoutSeconds: nil,
      automatic: .init(session: round.id, sequence: 1, detectedAt: date, reviewOnly: true),
      impactPosition: .lead, golferID: owner)
    defer { try? FileManager.default.removeItem(at: clip.folder) }
    let ring = try PortraitBuffer(fps: format.fps, mount: .landscape) { XCTFail($0) }
    let finished = expectation(description: "Last Lead clip survives disarm")
    for i in 0...80 {
      ring.append(try make(i))
      if i == 76 {
        ring.store(clip, impact: 100.5) { result in
          if case .failure(let error) = result { XCTFail(error.localizedDescription) }
          finished.fulfill()
        }
      }
      try await Task.sleep(for: .milliseconds(2))
    }
    ring.stop()
    await fulfillment(of: [finished], timeout: 10)
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .millisecondsSince1970
    let copy = try decoder.decode(FullSwingClip.self, from: Data(contentsOf: clip.sidecar))
    XCTAssertEqual(copy.golferID, owner)
    XCTAssertFalse(copy.manuallyKept)
    XCTAssertTrue(copy.summary.contains("Review only"))
    XCTAssertEqual(try XCTUnwrap(copy.automatic?.offsetSeconds), 0.5, accuracy: 0.001)
    XCTAssertGreaterThan(try XCTUnwrap(copy.clock?.seconds.last), 0.6)
    let summary = SessionSummary(round, shots: [], clips: [copy])
    XCTAssertTrue(summary.accepted.isEmpty)
    XCTAssertEqual(summary.unlinkedAttempts, 0)
    XCTAssertEqual(summary.recordings, [clip.id])
  }

  func testInactiveImpactCameraRejectsHistoryOnMainQueue() async {
    let camera = StrikeCamera()
    let failed = expectation(description: "No camera history before Start")
    camera.keepHistory(club: "PW", foam: nil) { result in
      XCTAssertTrue(Thread.isMainThread)
      if case .success = result { XCTFail("Unexpected history") }
      failed.fulfill()
    }
    await fulfillment(of: [failed], timeout: 3)
  }

  func testBadClockDisarmsAndRejectsLateSaves() throws {
    let sample = try frameMaker()
    XCTAssertThrowsError(try PortraitBuffer(fps: 0) { _ in })
    var failures = [String]()
    let ring = try PortraitBuffer(fps: format.fps) { failures.append($0) }
    let url = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mov")
    let reject: (Result<Double, Error>) -> Void = { result in
      if case .success = result { XCTFail("Unexpected movie") }
    }
    ring.save(to: url, impact: 100, done: reject)
    ring.save(to: url, impact: nil, done: reject)
    ring.append(try sample(0))
    ring.save(to: url, impact: .nan, done: reject)
    ring.append(try sample(0))
    ring.append(try sample(1))
    XCTAssertEqual(failures.count, 1)
    ring.save(to: url, impact: 100, done: reject)
    XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
  }
}
