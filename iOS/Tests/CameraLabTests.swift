import XCTest
@testable import SwingScope

final class CameraLabTests: XCTestCase {
  func testLeadRequiresOnePhysicalMainStreamAt1080p240() throws {
    let main = LabConfiguration(lenses: [.main], width: 1920, height: 1080, fps: 240)
    XCTAssertEqual(main, .lead)
    XCTAssertTrue(main.accepts(position: .lead, primary: .main))
    XCTAssertFalse(main.accepts(position: .lead, primary: .main, liveReads: true))
    XCTAssertTrue(main.accepts(position: .trail, primary: .main, liveReads: true))
    XCTAssertTrue(main.accepts(position: .behind, primary: .main, liveReads: true))
    XCTAssertFalse(main.accepts(position: .lead, primary: .ultraWide))
    for config in [
      LabConfiguration(lenses: [.ultraWide], width: 1920, height: 1080, fps: 240),
      LabConfiguration(lenses: [.main, .ultraWide], width: 1920, height: 1080, fps: 60),
      LabConfiguration(lenses: [.main], width: 1920, height: 1080, fps: 120),
      LabConfiguration(lenses: [.main], width: 1280, height: 720, fps: 240),
    ] {
      let primary = try XCTUnwrap(config.lenses.first)
      XCTAssertFalse(config.accepts(position: .lead, primary: primary))
      XCTAssertTrue(config.accepts(position: .trail, primary: primary))
    }
    let stream = LabStream(lens: .main, width: 1920, height: 1080, fps: 240, fieldOfView: 70.65,
      distortionCorrection: true, focusPositionAtOpen: 0.3, zoomFactor: 1)
    let old = try JSONDecoder().decode(LabStream.self, from: Data(
      #"{"lens":"ultraWide","width":1920,"height":1080,"fps":240,"fieldOfView":106.2}"#.utf8))
    XCTAssertNil(old.distortionCorrection)
    XCTAssertFalse(main.matches([old]))
    XCTAssertFalse(main.matches([stream, old]))
    XCTAssertTrue(main.matches([stream]))
    XCTAssertEqual(try JSONDecoder().decode(LabStream.self, from: JSONEncoder().encode(stream)), stream)
  }

  func testFrameMeterReportsActualRateAndResetsOnClockChange() throws {
    var meter = LabMeter()
    for n in 0...120 { meter.add(10 + Double(n) / 239.5) }
    XCTAssertEqual(try XCTUnwrap(meter.fps), 239.5, accuracy: 0.01)
    meter.add(9)
    XCTAssertNil(meter.fps)
    for n in 1...31 { meter.add(9 + Double(n) / 60) }
    XCTAssertEqual(try XCTUnwrap(meter.fps), 60, accuracy: 0.01)
  }

  func testPortraitAndLandscapeTapCorrespondToUncroppedSensor() throws {
    let wide = CGSize(width: 512, height: 288)
    let tall = CGSize(width: 288, height: 512)
    for p in [Pixel(0, 0), Pixel(959, 539), Pixel(321.2, 422.8)] {
      for portrait in [false, true] {
        let size = portrait ? tall : wide
        let screen = LabPreviewGeometry.point(p, size: size, portrait: portrait)
        let pixel = try XCTUnwrap(LabPreviewGeometry.pixel(screen, size: size, portrait: portrait))
        XCTAssertLessThan(pixel.distance(p), 0.0001)
      }
    }
    let p = try XCTUnwrap(LabPreviewGeometry.pixel(.zero, size: tall, portrait: true))
    XCTAssertEqual(p, Pixel(-0.5, 539.5))
    XCTAssertNil(LabPreviewGeometry.pixel(CGPoint(x: -1, y: 0), size: wide, portrait: false))
  }

  func testChosenFormatIsAlwaysARealPreset() {
    let fast = LabConfiguration(lenses: [.main], width: 1920, height: 1080, fps: 240)
    let dual = LabConfiguration(lenses: [.main, .ultraWide], width: 1920, height: 1080, fps: 60)
    let slow = LabConfiguration(lenses: [.main, .ultraWide], width: 1920, height: 1080, fps: 30)
    XCTAssertEqual(LabConfiguration.preferred([slow, fast, dual]), fast)
    XCTAssertEqual(LabConfiguration.preferred([slow, dual], like: fast), dual)
    XCTAssertNil(LabConfiguration.preferred([]))
  }

  func testReadAndMissMetadataSurviveOutsideTheScoringLibrary() throws {
    let player = UUID()
    XCTAssertNotEqual(LabTake.root(for: player), LabTake.root(for: nil))
    XCTAssertNotEqual(LabTake.root(for: player), Store.root(for: player))
    let folder = URL.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: folder) }
    let dual = LabConfiguration(lenses: [.main, .ultraWide], width: 1920, height: 1080, fps: 60)
    var take = LabTake(date: Date(), position: "lead", configuration: dual, primary: .ultraWide,
      setup: LabReadSetup(ball: Pixel(220, 300), target: Pixel(500, 290), height: 0.8),
      initialUp: V3(0, 1, 0), build: nil, detector: nil)
    take.readings = [
      LabReading(time: 400, mph: 51, elevation: 19, direction: -2, issue: nil, centers: 6),
      LabReading(time: 430, mph: nil, elevation: nil, direction: nil, issue: "No track", centers: 2)
    ]
    try take.save(in: folder)
    let decoded = try JSONDecoder().decode(LabTake.self, from: Data(contentsOf: folder.appendingPathComponent("take.json")))
    XCTAssertEqual(decoded.configuration, dual)
    XCTAssertEqual(decoded.setup, take.setup)
    XCTAssertEqual(decoded.primary, .ultraWide)
    XCTAssertEqual(decoded.readings, take.readings)
  }
}
