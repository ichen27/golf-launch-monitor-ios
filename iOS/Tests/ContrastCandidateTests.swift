import CoreVideo
import XCTest

@testable import SwingScope

final class ContrastCandidateTests: XCTestCase {
  private func frame(
    scale: Int, paint: (UnsafeMutablePointer<UInt32>, Int) -> Void = { _, _ in }
  ) throws -> ContrastFrame {
    var pixel: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(nil, 960 * scale, 540 * scale, kCVPixelFormatType_32BGRA, nil, &pixel),
      kCVReturnSuccess)
    let buffer = try XCTUnwrap(pixel)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(buffer, []), kCVReturnSuccess)
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(buffer)).assumingMemoryBound(
      to: UInt32.self)
    let row = CVPixelBufferGetBytesPerRow(buffer) / 4
    base.update(repeating: 0xff28_2828, count: row * 540 * scale)
    paint(base, row)
    CVPixelBufferUnlockBaseAddress(buffer, [])
    return try XCTUnwrap(ContrastFrame(buffer))
  }

  func testContrastMatchesPythonAtBothResolutionsAndPolarities() throws {
    // Expected moments from vision/contrast.py on this 12 by 8 patch over a gray background.
    for scale in [1, 2] {
      let back = try frame(scale: scale)
      let mark = try frame(scale: scale) { base, row in
        for y in (80 * scale)..<(88 * scale) {
          (base + y * row + 120 * scale).update(repeating: 0xffdc_c864, count: 12 * scale)
        }
      }
      let bright = mark.candidates(against: back)
      let dark = back.candidates(against: mark)
      XCTAssertEqual(bright.map(\.threshold), [23, 47])
      XCTAssertEqual(dark.map(\.threshold), [23, 47])
      for hit in bright + dark {
        XCTAssertEqual(hit.pixel.x, 125.5, accuracy: 0.00001)
        XCTAssertEqual(hit.pixel.y, 83.5, accuracy: 0.00001)
        XCTAssertEqual(hit.diameter, scale == 1 ? 9.165151 : 9.219544, accuracy: 0.00001)
        XCTAssertEqual(hit.major, scale == 1 ? 13.808210 : 13.844373, accuracy: 0.00001)
      }
      let first = try XCTUnwrap(bright.first)
      XCTAssertEqual(first.contrast, scale == 1 ? 94.117647 : 110.344828, accuracy: 0.00001)
      XCTAssertEqual(first.green, scale == 1 ? 152.941176 : 172.413793, accuracy: 0.00001)
      XCTAssertEqual(try XCTUnwrap(dark.first).contrast, -first.contrast, accuracy: 0.00001)
      XCTAssertEqual(try XCTUnwrap(dark.last).green, 40)
      let median = try XCTUnwrap(ContrastFrame.median(mark, back, back))
      XCTAssertTrue(median.candidates(against: back).isEmpty)
    }
  }

  func testContrastRejectsMismatchedResolutionAndExcessiveMotion() throws {
    let back = try frame(scale: 1)
    let large = try frame(scale: 2)
    XCTAssertTrue(large.candidates(against: back).isEmpty)
    XCTAssertNil(ContrastFrame.median(back, large, back))
    let clutter = try frame(scale: 1) { base, row in
      for y in stride(from: 4, to: 528, by: 12) {
        for x in stride(from: 4, to: 948, by: 12) {
          for j in 0..<6 {
            (base + (y + j) * row + x).update(repeating: 0xffff_ffff, count: 6)
          }
        }
      }
    }
    XCTAssertTrue(clutter.candidates(against: back).isEmpty)
  }
}
