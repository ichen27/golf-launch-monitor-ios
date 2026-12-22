import XCTest
@testable import SwingScope

final class BallContinuationTests: XCTestCase {
  private let readout = 0.0032
  private typealias Frame = (time: Double, luma: [UInt8])
  private let blank = [UInt8](repeating: 40, count: 960 * 540)

  // These are sensor columns and rows, before portrait display rotation.
  private func center(_ i: Int) -> Pixel {
    Pixel(Double(710 - 12 * i), Double(380 - 2 * i))
  }

  private func draw(_ image: inout [UInt8], _ i: Int, dy: Int = 0, radius: Int = 4, value: UInt8 = 210) {
    let p = center(i)
    for y in -radius...radius {
      for x in -radius...radius where x * x + y * y <= radius * radius {
        image[960 * (Int(p.y) + dy + y) + Int(p.x) + x] = value
      }
    }
  }

  private var frames: [Frame] {
    (0...13).map { i in
      var image = blank
      draw(&image, i, dy: i > 5 ? 1 : 0, radius: i >= 10 ? 3 : 4)
      return (Double(i) / 240, image)
    }
  }

  private var seeds: [SwingObservation] {
    (3...5).map { i in
      let p = center(i)
      return SwingObservation(time: Double(i) / 240 + readout * ((p.y + 0.5) / 540 - 0.5),
        pixel: p, confidence: 0.9, diameter: 8)
    }
  }

  private func extend(_ images: [Frame]) -> [SwingObservation] {
    BallContinuation.extend(seeds, frames: images, readout: readout)
  }

  func testUsesImageCentersAndAppliesReadoutOnceAsBallRecedes() throws {
    let track = extend(frames)
    XCTAssertEqual(track.count, 11)
    XCTAssertEqual(track.prefix(3).map(\.pixel), seeds.map(\.pixel))
    let last = try XCTUnwrap(track.last)
    XCTAssertEqual(last.pixel.x, center(13).x, accuracy: 0.001)
    XCTAssertEqual(last.pixel.y, center(13).y + 1, accuracy: 0.001)
    XCTAssertEqual(last.time, 13.0 / 240 + readout * ((last.pixel.y + 0.5) / 540 - 0.5), accuracy: 1e-9)
    XCTAssertLessThan(try XCTUnwrap(last.diameter), 7)
    XCTAssertLessThan(last.confidence, 0.9)
  }

  func testBlurredRecedingDiskExtendsFrom25To62Milliseconds() throws {
    // Project the ball at 62 m/s downrange and 14 m/s up. The apparent
    // diameter shrinks below five pixels while the exposure spans 2.6 px.
    var images = [Frame](), observed = [SwingObservation]()
    var truth = [Pixel]()
    for i in 0...15 {
      let t = Double(i) / 240
      let depth = 2.5 + 62 * t
      let p = Pixel(480 + 680 * (0.92 - 14 * t) / depth, 300 + 52 / depth)
      let r = 680 * 0.0213 / depth
      var image = blank
      for x in (Int(p.x) - 10)...(Int(p.x) + 10) {
        for y in (Int(p.y) - 10)...(Int(p.y) + 10) {
          var coverage = 0.0
          for offset in -2...2 {
            let d = hypot(Double(x) + Double(offset) * 0.65 - p.x, Double(y) - p.y)
            coverage += min(1, max(0, r + 0.5 - d)) / 5
          }
          image[y * 960 + x] = UInt8(40 + 172 * coverage)
        }
      }
      truth.append(p)
      images.append((t, image))
      if (1...6).contains(i) {
        observed.append(SwingObservation(time: t, pixel: p, confidence: 0.9, diameter: 2 * r))
      }
    }
    let track = BallContinuation.extend(observed, frames: images, readout: 0)
    XCTAssertEqual(track.count, 15)
    for (sample, projected) in zip(track, truth.dropFirst()) {
      XCTAssertLessThan(sample.pixel.distance(projected), 0.2)
      let diameter = 680 * 0.0426 / (2.5 + 62 * sample.time)
      XCTAssertEqual(try XCTUnwrap(sample.diameter), diameter, accuracy: 0.3)
    }
  }

  func testStopsAtOcclusionReversalOrOneFrameGlint() throws {
    var input = frames
    input[8].luma = blank
    XCTAssertEqual(extend(input).count, 5)
    draw(&input[8].luma, 6)
    XCTAssertEqual(extend(input).count, 5)
    input[7].luma = blank
    XCTAssertEqual(extend(input).count, seeds.count)
  }

  func testRejectsCompetingDiskAndLargeOrFaintBlob() throws {
    var input = frames
    draw(&input[6].luma, 6, dy: 12)
    XCTAssertEqual(extend(input).count, seeds.count)
    draw(&input[6].luma, 6, radius: 9)
    XCTAssertEqual(extend(input).count, seeds.count)
    input[6].luma = blank
    draw(&input[6].luma, 6, value: 72)
    XCTAssertEqual(extend(input).count, seeds.count)
  }

  func testStaticFeatureHasNoTemporalEvidence() throws {
    var input = frames
    for i in input.indices { draw(&input[i].luma, 6, dy: 1) }
    XCTAssertEqual(extend(input).count, seeds.count)
  }

  func testRejectsSkippedSamplesBadGridAndUnmatchedAnchor() throws {
    var input = frames
    input.remove(at: 6)
    XCTAssertEqual(extend(input).count, seeds.count)
    input = frames
    input[6].luma = [1, 2]
    XCTAssertEqual(extend(input).count, seeds.count)
    XCTAssertEqual(BallContinuation.extend(seeds, frames: frames, readout: 0).count, seeds.count)
    XCTAssertEqual(BallContinuation.extend(seeds, frames: frames, readout: .nan).count, seeds.count)
    XCTAssertEqual(BallContinuation.extend(Array(seeds.reversed()), frames: frames, readout: readout).count, seeds.count)
  }
}
