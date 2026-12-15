import CoreML
import CoreVideo
import XCTest

@testable import SwingScope

final class StudyDetectorTests: XCTestCase {
  func testUprightCropRoundTripAndBoundaryChecks() throws {
    let ball = Pixel(407.5, 368.5)
    let side = try StudyWindow(portrait: true, ball: ball)
    let angled = try StudyWindow(portrait: false, ball: ball)
    XCTAssertEqual(side.offset, Pixel(0, 262))
    XCTAssertEqual(side.address, Pixel(170.5, 145.5))
    XCTAssertEqual(angled.offset, Pixel(176, 222))
    XCTAssertEqual(angled.address, Pixel(231.5, 146.5))
    for w in [side, angled] {
      XCTAssertEqual(w.raw(w.address), ball)
      for p in [Pixel(0, 300), Pixel(400, 539), Pixel(-1, 100), Pixel(.nan, 300)] {
        XCTAssertThrowsError(try StudyWindow(portrait: w.portrait, ball: p))
      }
    }
  }

  func testSignedScanOnTheNativeSensorAxis() throws {
    let ball = Pixel(412, 305)
    for portrait in [true, false] {
      let w = try StudyWindow(portrait: portrait, ball: ball)
      let a = w.address
      let point = [a.x + 6, a.y - 5, 13, 0.5]
      let p = try XCTUnwrap(w.detection(point, at: 2, readout: 0.003))
      XCTAssertEqual(p.pixel, portrait ? Pixel(407, 299) : Pixel(418, 300))
      XCTAssertEqual(p.time, 2 + 0.003 * ((p.pixel.y + 0.5) / 540 - 0.5), accuracy: 1e-12)
      XCTAssertNil(w.detection([a.x, a.y, 10, 0.15], at: 1, readout: 0))
      XCTAssertNil(w.detection([-1, a.y, 10, 0.9], at: 1, readout: 0))
      XCTAssertNil(w.detection([a.x, a.y, .nan, 1], at: 1, readout: 0))
    }
  }

  func testUprightGrayscaleUsesTwoByTwoAreaAndReplicatedIntensity() throws {
    var raw: CVPixelBuffer?
    XCTAssertEqual(CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA, nil, &raw),
      kCVReturnSuccess)
    let buffer = try XCTUnwrap(raw)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(buffer, []), kCVReturnSuccess)
    let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddress(buffer))
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    memset(bytes, 0, 1080 * stride)
    // A blue block, a red pixel and a green block exercise channel order, averaging
    // before luminance, and the opposite direction of the portrait horizontal axis.
    for dy in 0...1 {
      for dx in 0...1 {
        let i = (600 + dy) * stride + (800 + dx) * 4
        bytes.storeBytes(of: UInt8(255), toByteOffset: i, as: UInt8.self)
        bytes.storeBytes(of: UInt8(255), toByteOffset: i + 8 + 1, as: UInt8.self)
      }
    }
    bytes.storeBytes(of: UInt8(255), toByteOffset: 602 * stride + 800 * 4 + 2, as: UInt8.self)
    CVPixelBufferUnlockBaseAddress(buffer, [])
    for portrait in [true, false] {
      let w = try StudyWindow(portrait: portrait, ball: Pixel(400, 300))
      let image = try w.grayscale(buffer)
      let index = Int(w.address.y) * StudyWindow.width + Int(w.address.x)
      XCTAssertEqual(image.count, 464 * 192)
      XCTAssertEqual(image[index], 29)
      XCTAssertEqual(image[index + (portrait ? 464 : 1)], 150)
      XCTAssertEqual(image[index + (portrait ? -1 : 464)], 19)
    }
  }

  func testStudyAndGeneralGridsStaySeparate() throws {
    let grid = try MLMultiArray(shape: [1, 4, 24, 58], dataType: .float32)
    let p = grid.dataPointer.assumingMemoryBound(to: Float.self)
    for i in 0..<grid.count { p[i] = i < 24 * 58 ? -30 : 0 }
    p[3 * 58 + 4] = -1.5
    let peaks = try TrajectoryDetector.peaks(grid, study: true)
    XCTAssertEqual(peaks.count, 1)
    let hit = try XCTUnwrap(peaks.first)
    XCTAssertEqual(hit.x, 32.5, accuracy: 1e-6)
    XCTAssertEqual(hit.y, 24.5, accuracy: 1e-6)
    XCTAssertLessThan(hit.score, 0.65)
    XCTAssertThrowsError(try TrajectoryDetector.peaks(grid))
    p[3 * 58 + 4] = -2.5
    XCTAssertTrue(try TrajectoryDetector.peaks(grid, study: true).isEmpty)
  }

  func testOptionalPairsRespectAvailability() throws {
    for portrait in [true, false] {
      if StudyDetector.available(portrait: portrait) {
        let detector = try StudyDetector(portrait: portrait, ball: Pixel(430, 300))
        XCTAssertThrowsError(try detector.candidates(gray: []))
        let rows = try detector.candidates(gray: [UInt8](repeating: 0, count: 464 * 192))
        XCTAssertTrue(rows.allSatisfy { $0.count == 7 && $0.allSatisfy(\.isFinite) })
      } else {
        XCTAssertThrowsError(try StudyDetector(portrait: portrait, ball: Pixel(430, 300)))
      }
    }
  }
}
