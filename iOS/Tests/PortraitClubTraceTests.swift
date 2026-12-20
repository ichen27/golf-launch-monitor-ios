import CoreML
import XCTest

@testable import SwingScope

final class PortraitClubTraceTests: XCTestCase {
  private let address = Pixel(230, 130)
  private let diameter = 10.0

  private func burst(moving: Bool) -> [[UInt8]] {
    var frames = Array(repeating: [UInt8](repeating: 100, count: 464 * 192), count: 16)
    for i in 0..<5 {
      let y = 166 - (moving ? i * 6 : 0)
      for v in (y - 5)...(y + 5) {
        for u in 220...240 {
          frames[i][v * 464 + u] = v >= y ? 30 : 210
        }
      }
    }
    return frames
  }

  func testApproachUsesOnlyEarlyFramesAndPreservesCropCoordinates() throws {
    var frames = burst(moving: true)
    let trace = try XCTUnwrap(
      PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertEqual(trace.points.count, 5)
    XCTAssertLessThan(trace.rmsPixels, 1.5)
    for (i, point) in trace.points.enumerated() {
      XCTAssertEqual(point.x, 230, accuracy: 2)
      XCTAssertEqual(point.y, 166 - Double(i * 6), accuracy: 2)
    }
    for i in 5..<16 { frames[i] = [] }
    let repeated = try XCTUnwrap(
      PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertEqual(repeated.points, trace.points)
    XCTAssertEqual(repeated.rmsPixels, trace.rmsPixels)
  }

  func testApproachRejectsStationaryOrMissingEvidence() {
    var frames = burst(moving: false)
    for i in 5..<16 {
      for y in 112...150 {
        for x in 210...250 { frames[i][y * 464 + x] = 240 }
      }
    }
    XCTAssertNil(PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    frames = burst(moving: true)
    frames[2] = []
    XCTAssertNil(PortraitClubTrace.approach(frames: frames, address: address, diameter: diameter))
    XCTAssertNil(
      PortraitClubTrace.approach(frames: burst(moving: true), address: address, diameter: .nan))
    XCTAssertNil(
      PortraitClubTrace.approach(
        frames: burst(moving: true), address: Pixel(-1, 200), diameter: diameter))
  }

  private func heatmaps(moving: Bool = true) throws -> MLMultiArray {
    let maps = try MLMultiArray(shape: [1, 5, 44, 80], dataType: .float32)
    let values = maps.dataPointer.assumingMemoryBound(to: Float.self)
    for i in 0..<maps.count { values[i] = -20 }
    for i in 0..<5 {
      let y = 33 - (moving ? i * 3 : 0)
      values[(i * 44 + y) * 80 + 42] = 8
    }
    return maps
  }

  func testLearnedCentersUseExtendedCropAndRejectPaddedRows() throws {
    let maps = try heatmaps()
    func decode(_ height: Int) -> PortraitClubTrace.Approach? {
      PortraitClubHead.decode(maps, left: 60, top: 80, rows: height,
        address: Pixel(230, 146), diameter: 10)
    }
    let result = try XCTUnwrap(decode(256))
    XCTAssertEqual(result.detector, "PortraitClub-v1")
    XCTAssertEqual(result.points.count, 5)
    XCTAssertEqual(result.points[0].x, 228.5, accuracy: 0.01)
    XCTAssertEqual(result.points[0].y, 212.5, accuracy: 0.01)
    XCTAssertEqual(result.points[4].y, 164.5, accuracy: 0.01)
    XCTAssertNil(decode(192))
    maps[0] = NSNumber(value: Float.nan)
    XCTAssertNil(decode(256))
  }

  func testLearnedCentersRejectStaticMotionAndOneMissingObservation() throws {
    func decode(_ maps: MLMultiArray) -> PortraitClubTrace.Approach? {
      PortraitClubHead.decode(maps, left: 60, top: 80, rows: 256,
        address: Pixel(230, 170), diameter: 10)
    }
    XCTAssertNil(decode(try heatmaps(moving: false)))
    let maps = try heatmaps()
    maps[33 * 80 + 42] = -5
    XCTAssertNil(decode(maps))
    XCTAssertNil(decode(try MLMultiArray(shape: [1, 5, 43, 80], dataType: .float32)))
  }

  func testLegacyApproachCanBeOpenedWithoutDetectorID() throws {
    let original = try XCTUnwrap(PortraitClubTrace.approach(
      frames: burst(moving: true), address: address, diameter: diameter))
    let data = try JSONEncoder().encode(original)
    let trace = try JSONDecoder().decode(PortraitClubTrace.Approach.self, from: data)
    XCTAssertNil(trace.detector)
    XCTAssertEqual(trace.points, original.points)
  }

  func testOptionalClubNetworkRejectsBlankAndIncompleteBursts() throws {
    let asset = PortraitAnalysis.directory.appending(path: "PortraitClub.bin")
    guard FileManager.default.fileExists(atPath: asset.path) else {
      throw XCTSkip("Optional portrait club model is absent.")
    }
    let net = try XCTUnwrap(PortraitClubHead.bundled)
    var blank = Array(repeating: [UInt8](repeating: 107, count: 464 * 256), count: 5)
    XCTAssertNil(try net.approach(frames: blank, address: address, diameter: 10))
    blank.removeLast()
    XCTAssertNil(try net.approach(frames: blank, address: address, diameter: 10))
  }
}
