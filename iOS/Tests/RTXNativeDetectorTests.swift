import CoreVideo
import XCTest

@testable import SwingScope

final class RTXNativeDetectorTests: XCTestCase {
  func testTrailRequiresOrdinaryRegulationRecording() {
    var setup = Calibration.initial
    setup.up = V3(0, 1, 0)
    XCTAssertTrue(StudyPipeline.supportsRTX(setup, fps: 240))
    XCTAssertFalse(StudyPipeline.supportsRTX(setup, fps: 120))
    setup.study = StudyOptions(spin: true)
    XCTAssertFalse(StudyPipeline.supportsRTX(setup, fps: 240))
    setup.study = StudyOptions()
    XCTAssertTrue(StudyPipeline.supportsRTX(setup, fps: 240))
    setup.foam = PracticeBall()
    XCTAssertFalse(StudyPipeline.supportsRTX(setup, fps: 240))
    setup.foam = nil
    setup.up = V3(-1, 0, 0)
    XCTAssertFalse(StudyPipeline.supportsRTX(setup, fps: 240))
  }

  func testBehindKeepsFoamAndImpactStationsSeparate() {
    func clip(_ view: FullSwingViewpoint = .trailArm, fps: Int = 240) -> FullSwingClip {
      FullSwingClip(
        id: UUID(), requestedAt: Date(), club: "Driver", mount: view.mount,
        capture: CaptureInfo(
          fps: fps, width: 1920, height: 1080, exposure: 0.001, iso: 200,
          camera: "Test", demo: false),
        viewpoint: view, lensCM: 90, teeMM: 42, alignment: nil, focalPixels: 1354,
        upRaw: [-1, 0, 0], configuredReadoutSeconds: 0.0025)
    }
    var standard = clip()
    XCTAssertTrue(PortraitAnalysis.supportsRTX(standard))
    XCTAssertFalse(PortraitAnalysis.supportsRTX(clip(fps: 120)))
    XCTAssertFalse(PortraitAnalysis.supportsRTX(clip(.rear)))
    standard.impactPosition = .lead
    XCTAssertFalse(PortraitAnalysis.supportsRTX(standard))
    standard.impactPosition = nil
    standard.foam = PracticeBall()
    XCTAssertFalse(PortraitAnalysis.supportsRTX(standard))
  }

  func testBundledNativeDetectorsAcceptExistingCameraShapes() throws {
    guard Assets.rtxNativeDirectory != nil else { throw XCTSkip("No RTX pack in this build") }
    // A synthetic disk exercises the full Swift crop and Core ML paths, including
    // the different grayscale and BGRA layouts. This is not an accuracy test.
    let behind = try PortraitDetector(rtx: true)
    XCTAssertTrue(behind.usesRTX)
    let burst = (0..<16).map { frame -> [UInt8] in
      let dx = max(0, frame - 6)
      let (cx, cy) = (181 + dx * 6, 102 - dx * 3)
      var pixels = [UInt8](repeating: 45, count: 464 * 192)
      for y in -6...6 {
        for x in -6...6 where x * x + y * y <= 36 {
          pixels[(cy + y) * 464 + cx + x] = 233
        }
      }
      return pixels
    }
    let setup = try XCTUnwrap(behind.setup(burst[0], x: 181, y: 102))
    XCTAssertEqual(setup[0], 181, accuracy: 3)
    XCTAssertEqual(setup[1], 102, accuracy: 3)
    let detections = try behind.candidates(burst)
    XCTAssertEqual(detections.count, 16)
    XCTAssertTrue(detections.allSatisfy { !$0.isEmpty && $0.allSatisfy { $0.count == 7 } })

    let patch = try Detector(rtx: true)
    let dense = try XCTUnwrap(TrajectoryDetector(rtx: true))
    var buffer: CVPixelBuffer?
    let status = CVPixelBufferCreate(
      kCFAllocatorDefault, 960, 540, kCVPixelFormatType_32BGRA, nil, &buffer)
    XCTAssertEqual(status, kCVReturnSuccess)
    let image = try XCTUnwrap(buffer)
    for i in 0..<2 {
      let (cx, cy) = (462 + 14 * i, 281 - 4 * i)
      try paintDisk(image, cx: cx, cy: cy)
      let t = Double(i) / 240
      for candidates in [
        try patch.detections(image, at: t, readout: 0),
        try dense.detections(image, at: t, readout: 0),
      ] {
        XCTAssertTrue(candidates.contains { $0.pixel.distance(Pixel(Double(cx), Double(cy))) < 2 })
      }
    }
  }

  private func paintDisk(_ image: CVPixelBuffer, cx: Int, cy: Int) throws {
    XCTAssertEqual(CVPixelBufferLockBaseAddress(image, []), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(image, []) }
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(image))
    let stride = CVPixelBufferGetBytesPerRow(image) / 4
    let pixels = base.assumingMemoryBound(to: UInt32.self)
    pixels.update(repeating: 0xFF2D2D2D, count: stride * 540)
    for y in -6...6 {
      for x in -6...6 where x * x + y * y <= 36 {
        pixels[(cy + y) * stride + cx + x] = 0xFFE9E9E9
      }
    }
  }
}

#if os(iOS)
  extension RTXNativeDetectorTests {
    private func reading(_ club: String, speed: Double = 100) throws -> (FullSwingClip, RTXReading) {
      var clip = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: club, mount: .portrait,
        capture: CaptureInfo(
          fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
          camera: "Test", demo: false),
        viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil, focalPixels: 1354,
        upRaw: [-1, 0, 0], configuredReadoutSeconds: 0.0025)
      clip.clock = try FullSwingClock(times: (0..<30).map { Double($0) / 240 }, requestedFPS: 240)
      clip.automatic = .init(session: UUID(), sequence: 1, detectedAt: Date(), offsetSeconds: 0.05,
        ballRaw: Pixel(400, 300))
      let points: [RTXReading.Point] = [
        .init(seconds: 0, x: 90, y: 110, confidence: 0.9),
        .init(seconds: 0.004, x: 100, y: 104, confidence: 0.9),
      ]
      return (clip, RTXReading(view: "behind", club: club, teeMM: 0, registration: 0.99,
        balls: points, heads: points, estimates: [
          "ball_mph": speed, "elevation_deg": 22, "direction_deg": 1,
          "spin_rpm": 6800, "axis_deg": 2, "club_mph": 78, "attack_deg": -3,
          "path_deg": 0, "face_deg": 1, "loft_deg": 30, "lateral_mm": 1, "height_mm": 2,
        ]))
    }

    func testLaunchOnlyClubsMayShowEstimatedSpinWithoutUnlockingScoring() throws {
      let clubs = ClubBag.groups.flatMap(\.clubs).filter { PortraitGeometry.clubKey($0) == nil }
      XCTAssertEqual(clubs.count, 22)
      for club in clubs {
        let (clip, evidence) = try reading(club)
        var result = PortraitAnalysis(clipID: clip.id, model: PortraitAnalysis.version(for: clip),
          frame: 12, manual: false, addressRefined: true, values: [100, 22, 1],
          track: [[7, 100, 110, 12, 1], [8, 102, 104, 12, 1]], optical: nil, flight: nil)
        XCTAssertTrue(result.hasLaunchFit)
        result.rtxDetector = true
        result.rtx = evidence
        XCTAssertEqual(result.reviewSpin(clip), 6800)
        result.freezePracticeFlight(clip)
        XCTAssertNil(result.rtxPracticeFlight)
        XCTAssertNil(result.projection)
        XCTAssertNil(SharedImpactCapture.behind(result, club: club))
        result.timingUncertain = true
        XCTAssertNil(result.reviewSpin(clip))
        result.timingUncertain = nil
        result.rtx = try reading(club, speed: 50).1
        XCTAssertNil(result.reviewSpin(clip))
      }
    }

    func testPracticeKeepsOriginalFitAndFreezesSelectedProjection() throws {
      guard RTXPack.impact != nil, PortraitAnalysis.available else {
        throw XCTSkip("No Behind camera pack in this build")
      }
      let (clip, evidence) = try reading("PW 46°")
      let values: [Double] = [100, 22, 1, 78, 30, 0, 1, -3, 1, 2, 6100, 1]
      let flight = try XCTUnwrap(PortraitAnalysis.project(values))
      var result = PortraitAnalysis(clipID: clip.id, model: PortraitAnalysis.version(for: clip),
        frame: 12, manual: false, addressRefined: true, values: values,
        track: [[7, 100, 110, 12, 1], [8, 102, 104, 12, 1]], optical: nil, flight: flight)
      result.rtx = evidence
      result.rtxDetector = true
      result.freezePracticeFlight(clip)
      let saved = try JSONDecoder().decode(PortraitAnalysis.self, from: JSONEncoder().encode(result))
      XCTAssertEqual(saved.rtxPracticeFlight?.launch.rpm, 6800)
      XCTAssertEqual(saved.rtxPracticeFlight?.launch.mph, 100)
      XCTAssertEqual(saved.projection?.launch.rpm, 6100)
    }
  }
#endif
