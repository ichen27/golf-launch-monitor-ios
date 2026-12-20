import CoreVideo
import XCTest

@testable import SwingScope

final class FoamTriggerTests: XCTestCase {
  private let zone = PortraitZone(minX: 559, maxX: 808, minY: 60, maxY: 309)
  private let mark = Pixel(664, 180)
  private let grass: UInt32 = 0x183f2c
  private let red: UInt32 = 0xc31e19

  private func frame(
    _ ball: UInt32?, mat: UInt32 = 0x183f2c, at point: Pixel? = nil,
    radius: Int = 11
  ) throws -> CVPixelBuffer {
    var raw: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA, nil, &raw), kCVReturnSuccess)
    let image = try XCTUnwrap(raw)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(image, []), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(image, []) }
    let p = try XCTUnwrap(CVPixelBufferGetBaseAddress(image)).assumingMemoryBound(to: UInt32.self)
    let w = CVPixelBufferGetBytesPerRow(image) / 4
    p.initialize(repeating: 0xff00_0000 | mat, count: w * 1080)
    if let ball {
      let x = 2 * Int((point ?? mark).x)
      let y = 2 * Int((point ?? mark).y)
      for v in -radius...radius {
        for u in -radius...radius where hypot(Double(u) - 0.5, Double(v) - 0.5) < Double(radius) {
          p[(y + v) * w + x + u] = 0xff00_0000 | ball
        }
      }
    }
    return image
  }

  private func feed(_ tr: PortraitTrigger, _ image: CVPixelBuffer, _ ticks: Range<Int>)
    -> [PortraitTrigger.State]
  {
    ticks.map { tr.observe(image, at: Double($0) / 240) }
  }

  func testColoredBallsAcrossContrastingSurfacesAndSizes() throws {
    // Includes a blue disk close to turf luminance, dark-on-light and green-on-green.
    let colors: [UInt32] = [
      0xebebeb, 0xe6cc22, 0xe6671a, red, 0xe64b8e, 0x1932b9, 0x29aa3f, 0x161616,
    ]
    for mat in [grass, 0xb4b9aa] {
      let bare = try frame(nil, mat: mat)
      for color in colors {
        for radius in [8, 11, 14] {
          let disk = try frame(color, mat: mat, radius: radius)
          let tr = try PortraitTrigger(zone: zone, foam: true)
          let label = String(format: "ball %06x mat %06x radius %d", color, mat, radius)
          XCTAssertEqual(feed(tr, disk, 0..<75).last, .armed, label)
          XCTAssertLessThan(try XCTUnwrap(tr.center).distance(mark), 2, label)
          XCTAssertEqual(feed(tr, bare, 75..<345).filter { $0 == .departed }.count, 1, label)
        }
      }
    }
  }

  func testAngledMatLabelCannotArmFoamOrHideNextBall() throws {
    let label = try frame(nil)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(label, []), kCVReturnSuccess)
    do {
      defer { CVPixelBufferUnlockBaseAddress(label, []) }
      let pixels = try XCTUnwrap(CVPixelBufferGetBaseAddress(label))
        .assumingMemoryBound(to: UInt32.self)
      let stride = CVPixelBufferGetBytesPerRow(label) / 4
      let c = cos(Double.pi / 6)
      for v in -20...20 {
        for u in -20...20 {
          let x = Double(u) - 0.5
          let y = Double(v) - 0.5
          if abs(x * c + y * 0.5) < 12, abs(y * c - x * 0.5) < 8 {
            pixels[(2 * Int(mark.y) + v) * stride + 2 * Int(mark.x) + u] = 0xffeb_ebeb
          }
        }
      }
    }
    let tr = try PortraitTrigger(zone: zone, foam: true)
    XCTAssertTrue(feed(tr, label, 0..<120).allSatisfy { $0 == .searching })
    XCTAssertNil(tr.center)
    let placed = try frame(red, at: Pixel(704, 190))
    XCTAssertEqual(feed(tr, placed, 120..<200).last, .armed)
    XCTAssertLessThan(try XCTUnwrap(tr.center).distance(Pixel(704, 190)), 2)
  }

  func testRecheckLongWaggleAndRetainMatFlipAtOriginalTime() throws {
    let tr = try PortraitTrigger(zone: zone, foam: true)
    let ball = try frame(red)
    let club = try frame(nil, mat: 0x3d403a)
    let backing = try frame(nil, mat: 0xe9e4df)
    XCTAssertEqual(feed(tr, ball, 0..<85).last, .armed)
    let cover = feed(tr, club, 85..<323)
    XCTAssertTrue(cover.allSatisfy { $0 == .checking })
    let back = feed(tr, ball, 323..<360)
    XCTAssertEqual(back.last, .armed)
    XCTAssertFalse(back.contains(.departed))
    XCTAssertNil(tr.impactTime)
    for i in 360..<640 {
      if tr.observe(backing, at: Double(i) / 240) == .departed {
        XCTAssertEqual(try XCTUnwrap(tr.impactTime), 359.0 / 240, accuracy: 0.00001)
        return
      }
    }
    XCTFail("Lost the candidate when the backing replaced the mat")
  }

  func testFastOutboundSurvivesReboundAndNextColor() throws {
    let tr = try PortraitTrigger(zone: zone, foam: true)
    let ball = try frame(red)
    XCTAssertEqual(feed(tr, ball, 0..<75).last, .armed)
    for i in 0..<3 {
      let p = Pixel(mark.x - Double(14 + 11 * i), mark.y + Double(4 * i))
      let current = tr.observe(try frame(red, at: p), at: Double(75 + i) / 240)
      XCTAssertEqual(current, i == 2 ? .departed : .checking)
    }
    XCTAssertEqual(try XCTUnwrap(tr.impactTime), 74.0 / 240, accuracy: 0.00001)
    XCTAssertFalse(feed(tr, ball, 78..<85).contains(.departed))
    let next = Pixel(712, 194)
    XCTAssertEqual(feed(tr, try frame(0x1932b9, at: next), 85..<165).last, .armed)
    XCTAssertLessThan(try XCTUnwrap(tr.center).distance(next), 2)
  }

  func testNoLockOnBlankAndWarningForFaintDisk() throws {
    let tr = try PortraitTrigger(zone: zone, foam: true)
    let blank = try frame(nil)
    XCTAssertTrue(feed(tr, blank, 0..<80).allSatisfy { $0 == .searching })
    XCTAssertEqual(feed(tr, try frame(0x535353, mat: 0x444444), 80..<160).last, .lowContrast)
    XCTAssertNil(tr.center)
    XCTAssertEqual(feed(tr, blank, 160..<180).last, .searching)
    XCTAssertEqual(feed(tr, try frame(red), 180..<260).last, .armed)
  }

  func testTwoMarksAndChangedBallAtSameAddress() throws {
    let tr = try PortraitTrigger(ballRaw: mark, foam: true)
    XCTAssertEqual(feed(tr, try frame(red), 0..<80).last, .armed)
    let changed = feed(tr, try frame(0x1932b9), 80..<360)
    XCTAssertFalse(changed.contains(.departed))
    XCTAssertEqual(changed.last, .armed)
    let clear = try frame(nil, mat: 0x1932b9)
    XCTAssertEqual(feed(tr, clear, 360..<640).filter { $0 == .departed }.count, 1)
  }

  @MainActor func testObservationAloneNeverReservesAStroke() {
    let play = PortraitPlay()
    play.receive(.lowContrast)
    XCTAssertFalse(play.armed)
    play.receive(.armed)
    play.receive(.checking)
    XCTAssertFalse(play.armed)
    XCTAssertNil(play.reservation)
    XCTAssertEqual(play.saving, 0)
    play.receive(.armed)
    XCTAssertTrue(play.armed)
    XCTAssertEqual(play.count, 0)
    play.receive(.review(UUID()))
    XCTAssertNil(play.reservation)
    XCTAssertEqual(play.reads, 0)
  }
}
