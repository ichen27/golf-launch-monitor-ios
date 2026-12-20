import SwiftUI
import XCTest

@testable import SwingScope

final class ShotInspectionTests: XCTestCase {
  private func example() throws -> ImpactReading {
    let result = PortraitAnalysis(
      clipID: UUID(), model: PortraitAnalysis.version, frame: 8, manual: false,
      addressRefined: true,
      values: [110, 17.9, 3, 82, 24, -3, 5, -4, 7.5, -3.5, 6200, 10],
      track: [], optical: nil, flight: nil, clubFromLaunch: true)
    return try XCTUnwrap(ImpactReading.portrait(result, club: "7 iron"))
  }

  func testSupportedContactAndSpinComponents() throws {
    let reading = try example()
    XCTAssertTrue(reading.inferred)
    XCTAssertEqual(reading.strikeAcross, 7.5)
    XCTAssertEqual(reading.strikeHeight, -3.5)
    XCTAssertEqual(ImpactReading.strike(reading.strikeAcross, vertical: false), "7.5 mm toe")
    XCTAssertEqual(ImpactReading.strike(reading.strikeHeight, vertical: true), "3.5 mm low")
    let components = try XCTUnwrap(reading.spinComponents)
    XCTAssertEqual(hypot(components.back, components.side), 6200, accuracy: 0.0001)
    XCTAssertEqual(components.side, 1076.62, accuracy: 0.05)
    XCTAssertEqual(ImpactReading.number(-0.01, "yd", lateral: true), "0.0 yd")
    XCTAssertEqual(ImpactReading.number(-6.3, "yd", lateral: true), "6.3 yd L")
    XCTAssertEqual(ImpactReading.number(.nan, "yd"), "—")
  }

  func testAnglesUseSameScaleAndCorrectOrientationInBothViews() {
    let top = ImpactPlane.top.vector(30)
    XCTAssertEqual(top.dx, 0.5, accuracy: 0.0001)
    XCTAssertLessThan(top.dy, 0)
    let side = ImpactPlane.side.vector(30)
    XCTAssertEqual(side.dy, -0.5, accuracy: 0.0001)
    XCTAssertGreaterThan(side.dx, 0)
    XCTAssertLessThan(ImpactPlane.top.vector(-4).dx, 0)
    XCTAssertGreaterThan(ImpactPlane.side.vector(-4).dy, 0)
  }

  func testFoamLaunchDoesNotAcquireInventedContactOrSpin() {
    let reading = ImpactReading.camera(
      Launch(mph: 38, elevation: 15, direction: 2, impactSeconds: 0.8, medianPixelError: 0.2),
      club: "Driver", delivery: nil, spin: nil, foam: true)
    XCTAssertEqual(reading.ball, 38)
    XCTAssertTrue(reading.wood)
    XCTAssertNil(reading.smash)
    XCTAssertNil(reading.strikeAcross)
    XCTAssertNil(reading.strikeHeight)
    XCTAssertNil(reading.spinComponents)
    XCTAssertNil(reading.face)
    XCTAssertNil(ImpactReading(spin: 4100).spinComponents)
    XCTAssertEqual(ImpactReading.strike(nil, vertical: true), "—")
  }

  func testSavedGameWithoutClipKeepsItsLaunchAndOwnAim() throws {
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    let game = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "Driver",
      launch: GameLaunch(speed: 143, loft: 12, direction: -4, spin: 2800, axis: -6),
      aim: .pi / 2, wind: 0, bearing: 0, start: [12, 7], first: [2, 107], end: [14, 140],
      lie: "fairway", land: "fairway", penalty: false, putts: nil, picked: false,
      remaining: 9, carry: 100, total: 133, peak: 24, hang: 3, time: 4, trace: [])
    shot.game = game
    let reading = try XCTUnwrap(ImpactReading.saved(shot))
    XCTAssertEqual(reading.ball, game.launch.speed)
    XCTAssertEqual(reading.direction, game.launch.direction)
    XCTAssertNil(reading.face)
    XCTAssertNil(reading.path)
    XCTAssertNil(reading.strikeAcross)
    XCTAssertEqual(try XCTUnwrap(game.deviation(at: game.first)), 5.71059, accuracy: 0.0001)
    XCTAssertLessThan(try XCTUnwrap(game.deviation(at: game.end)), 0)
    XCTAssertNil(game.deviation(at: game.start))
    XCTAssertNil(game.deviation(at: []))
  }

  @MainActor func testImpactLayoutAtPhoneWidth() throws {
    let diagram = ImpactDiagram(data: try example())
      .frame(width: 338).background(ink).environment(\.colorScheme, .dark)
    let image = try XCTUnwrap(ImageRenderer(content: diagram).uiImage)
    XCTAssertEqual(image.size.width, 338, accuracy: 1)
    XCTAssertGreaterThan(image.size.height, 700)
    let capture = XCTAttachment(image: image)
    capture.name = "7-iron-impact"
    capture.lifetime = .keepAlways
    add(capture)
  }
}
