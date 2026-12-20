import AVFoundation
import XCTest

@testable import SwingScope

final class RTXCameraTests: XCTestCase {
  func testClockRejectsMissingDuplicateAndWrongRate() {
    let times = (0...28).map { Double($0) / 240 }
    let impact = times[18]
    XCTAssertEqual(RTXInference.window(times, impact: impact), 18)
    var gap = times
    gap.remove(at: 15)
    XCTAssertNil(RTXInference.window(gap, impact: impact))
    gap.insert(gap[15], at: 15)
    XCTAssertNil(RTXInference.window(gap, impact: impact))
    XCTAssertNil(RTXInference.window(times.map { $0 * 2 }, impact: impact * 2))
    XCTAssertNil(RTXInference.window(times, impact: times[21]))
  }

  func testCropBoundsAndChannels() throws {
    XCTAssertNil(RTXCrop.box(Pixel(.nan, 200), view: "trail"))
    XCTAssertNil(RTXCrop.box(Pixel(20, 20), view: "behind"))
    XCTAssertNil(RTXCrop.box(Pixel(460, 300), view: "lead"))
    var buffer: CVPixelBuffer?
    XCTAssertEqual(CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA, nil, &buffer), 0)
    let pixel = try XCTUnwrap(buffer)
    let anchor = Pixel(480, 270)
    CVPixelBufferLockBaseAddress(pixel, [])
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(pixel))
    for y in 0..<1080 {
      let row = base.advanced(by: y * CVPixelBufferGetBytesPerRow(pixel))
        .assumingMemoryBound(to: UInt32.self)
      for x in 0..<1920 { row[x] = x < 960 ? 0xFF112233 : 0xFF332211 }
    }
    CVPixelBufferUnlockBaseAddress(pixel, [])
    let trail = try XCTUnwrap(RTXCrop.rgb(pixel, anchor: anchor, view: "trail"))
    let behind = try XCTUnwrap(RTXCrop.rgb(pixel, anchor: anchor, view: "behind"))
    XCTAssertEqual(Array(trail.prefix(3)), [17, 34, 51])
    XCTAssertEqual(Array(trail[540...542]), [51, 34, 17])
    XCTAssertEqual(Array(behind[540...542]), [17, 34, 51])
    XCTAssertEqual(Array(behind.suffix(3)), [51, 34, 17])
  }

  func testRejectsReversalsAndStationaryDetections() {
    func points(_ positions: [Double]) -> [RTXReading.Point] {
      positions.enumerated().map {
        .init(seconds: Double($0.offset) / 240, x: $0.element, y: 10, confidence: 0.9)
      }
    }
    XCTAssertTrue(RTXReading.moving(points([65, 40, 20]), minimum: 6))
    XCTAssertFalse(RTXReading.moving(points([40, 40, 41]), minimum: 6))
    XCTAssertFalse(RTXReading.moving(points([40, 80, 60]), minimum: 6))
    XCTAssertFalse(RTXReading.moving(points([40]), minimum: 6))
  }
}

extension RTXCameraTests {
  private struct Example: Decodable {
    let club, view, name, kind: String
    let teeMM, speed, loft, direction, spin, axis: Double
  }

  /// Development-only replay. Reference launch is injected only *after* reading
  /// the images, to exercise the save boundary in isolation from camera fitting.
  func testOptionalDevelopmentReplay() async throws {
    let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent(".rtx-replay")
    let manifest = folder.appendingPathComponent("manifest.json")
    guard FileManager.default.fileExists(atPath: manifest.path) else {
      throw XCTSkip("Private development fixtures absent")
    }
    let items = try JSONDecoder().decode([Example].self, from: Data(contentsOf: manifest))
    XCTAssertNotNil(RTXPack.directory)
    XCTAssertNotNil(RTXPack.impact)
    var detected = [String: Int]()
    var selected = [String: Int]()
    var controls = 0
    for item in items {
      let pixels = try Data(contentsOf: folder.appendingPathComponent(item.name))
      let n = 192 * 192 * 3
      XCTAssertEqual(pixels.count, 27 * n)
      let frames = (0..<27).map { j in
        RTXInference.Frame(time: Double(j) / 240, rgb: Array(pixels[(j * n)..<((j + 1) * n)]))
      }
      // Reconstruct the user-locked center from the seated frame, with no labels.
      let detector = try RTXJointEncoder(directory: XCTUnwrap(RTXPack.directory))
      let output = try detector.track(reference: frames[0].rgb, frames: [frames[0].rgb])
      guard let center = output.first?.ball else { continue }
      let evidence = try await RTXInference.shared.read(frames, impact: 18.0 / 240,
        view: item.view, target: Pixel(center.x, center.y), club: item.club, teeMM: item.teeMM)
      guard item.kind == "strike" else {
        controls += 1
        XCTAssertNil(evidence)
        continue
      }
      guard let evidence else { continue }
      detected[item.view, default: 0] += 1
      let view = try XCTUnwrap(SharedImpact.View(rawValue: item.view))
      var shot = try fixture(item, view)
      let original = shot
      shot.applyRTX(evidence)
      if shot.rtx?.used == true {
        selected[item.view, default: 0] += 1
        let decoded = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
        XCTAssertEqual(decoded.launchForPlay, shot.launchForPlay)
        XCTAssertEqual(decoded.launchForPlay?.speed, item.speed)
        XCTAssertEqual(decoded.launchForPlay?.spin, shot.sharedImpact?.selected?.prediction.rpm)
        var damaged = decoded
        damaged.rtx = nil
        XCTAssertNil(damaged.launchForPlay)
      }
      var blocked = try fixture(item, view, opticalOnly: true)
      blocked.applyRTX(evidence)
      XCTAssertNil(blocked.rtx)
      XCTAssertEqual(blocked.rangeFlight?.launch, original.rangeFlight?.launch)
    }
    print("RTX development observations", detected, "selections with supplied launch", selected,
      "controls", controls)
    XCTAssertEqual(Set(detected.keys), Set(["behind", "trail", "lead"]))
    XCTAssertEqual(Set(selected.keys), Set(["behind", "trail", "lead"]))
    XCTAssertGreaterThan(controls, 0)
  }

  private func fixture(_ ex: Example, _ view: SharedImpact.View, opticalOnly: Bool = false) throws -> Shot {
    let launch = Launch(mph: ex.speed, elevation: ex.loft, direction: ex.direction,
      impactSeconds: 0.075, medianPixelError: 0.5)
    let spin = SpinReading(source: .estimated, rpm: ex.spin, axisDegrees: ex.axis, reason: "Fixture")
    let capture = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.0001,
      iso: 150, camera: "Fixture", demo: false)
    var setup = Calibration.initial
    setup.opticalOnly = opticalOnly
    var shot = Shot(calibration: setup, capture: capture, reference: Reference(club: ex.club),
      analysis: Analysis(times: [], track: [], launch: launch, status: "Fixture", spin: spin))
    if view == .behind { shot.portraitClipID = shot.id }
    if view == .lead { shot.impactCamera = .lead; shot.impactClub = ex.club }
    shot.rangeFlight = try XCTUnwrap(RegulationFlight.flight(.init(mph: ex.speed, elevation: ex.loft,
      direction: ex.direction, rpm: ex.spin, axis: ex.axis), optical: false))
    shot.sharedImpact = SharedImpact.analyze(view: view, club: ex.club,
      readings: [.mph: .init(ex.speed, .tracked), .elevation: .init(ex.loft, .tracked),
        .direction: .init(ex.direction, .tracked)], spin: spin)
    return shot
  }
}

extension RTXCameraTests {
  /// This diagnostic supplies contact time. It measures the availability of
  /// delivery evidence on old clips, never trigger recall or shot accuracy.
  func testOptionalPhoneMovieReader() async throws {
    struct Clip: Decodable {
      let movie, view, club: String
      let anchor: [Double]
      let impact, tee: Double
    }
    let manifest = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent(".rtx-replay/replay.json")
    guard FileManager.default.fileExists(atPath: manifest.path) else {
      throw XCTSkip("Private phone fixtures absent")
    }
    let items = try JSONDecoder().decode([Clip].self, from: Data(contentsOf: manifest))
    var total = [String: Int]()
    var supported = [String: Int]()
    for item in items.sorted(by: { $0.view < $1.view }) {
      XCTAssertTrue(FileManager.default.fileExists(atPath: item.movie))
      total[item.view, default: 0] += 1
      let reading = await RTXInference.shared.movie(URL(fileURLWithPath: item.movie),
        view: item.view, anchor: Pixel(item.anchor[0], item.anchor[1]),
        impact: item.impact, club: item.club, teeMM: item.tee)
      if let reading {
        XCTAssertEqual(reading.club, item.club)
        XCTAssertEqual(reading.view, item.view)
        XCTAssertEqual(reading.estimates.count, 14)
        supported[item.view, default: 0] += 1
      }
    }
    print("RTX supplied contact times", total, "registered with evidence", supported)
  }
}
