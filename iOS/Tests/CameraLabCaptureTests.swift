import XCTest

@testable import SwingScope

final class CameraLabCaptureTests: XCTestCase {
  private func format(_ index: Int, _ maximum: Double, minimum: Double = 1,
    height: Int = 1080, multiCam: Bool = false) -> LabCapturePlan.Format {
    .init(index: index, width: height * 16 / 9, height: height, minimum: minimum,
      maximum: maximum, multiCam: multiCam)
  }

  func testTwoFastSingleLensesDoNotImplyFastDualCapture() {
    let formats = [format(36, 240), format(29, 60, multiCam: true), format(26, 30, multiCam: true)]
    let plans = LabCapturePlan.available([.main: formats, .ultraWide: formats], paired: true)
    for lens in [LabLens.main, .ultraWide] {
      let singles = plans.filter { $0.config.lenses == [lens] }
      XCTAssertEqual(singles.map { $0.config.fps }, [240, 120, 60, 30])
    }
    let pairs = plans.filter { $0.config.lenses == [.main, .ultraWide] }
    XCTAssertEqual(pairs.map { $0.config.fps }, [60, 30])
    XCTAssertEqual(pairs.map(\.indices), [[29, 29], [26, 26]])
  }

  func testLeadMainAcceptsFractional240AndRejectsSlowerFormats() {
    let fractional = format(1, 240_000.0 / 1001)
    let slow = format(2, 239)
    let available = LabCapturePlan.available([.main: [slow, fractional]], paired: false)
    XCTAssertEqual(available.first(where: { $0.config == .lead })?.indices, [1])
    XCTAssertFalse(LabCapturePlan.available([.main: [slow]], paired: false).contains { $0.config == .lead })
  }

  func testDualCaptureRequiresDevicePairAndCommonResolutionAndRate() {
    let main = [format(1, 60, multiCam: true), format(2, 120, height: 720)]
    let ultra = [format(3, 30, multiCam: true), format(4, 60, height: 720, multiCam: true)]
    let formats: [LabLens: [LabCapturePlan.Format]] = [.main: main, .ultraWide: ultra]
    XCTAssertTrue(LabCapturePlan.available(formats, paired: false).allSatisfy { $0.config.lenses.count == 1 })
    let pairs = LabCapturePlan.available(formats, paired: true).filter { $0.config.lenses.count == 2 }
    XCTAssertEqual(pairs.map(\.config), [.init(lenses: [.main, .ultraWide], width: 1920, height: 1080, fps: 30)])
    XCTAssertEqual(pairs.first?.indices, [1, 3])
  }

  func testOnlyAvailablePresetsAreOfferedOnce() {
    let formats = [format(1, 120, minimum: 120, height: 720),
      format(2, 120, minimum: 120, height: 720), format(3, 60, height: 2160)]
    let plans = LabCapturePlan.available([.telephoto: formats], paired: true)
    XCTAssertEqual(plans.map(\.config), [.init(lenses: [.telephoto], width: 1280, height: 720, fps: 120)])
    XCTAssertTrue(LabCapturePlan.available([:], paired: true).isEmpty)
  }
}
