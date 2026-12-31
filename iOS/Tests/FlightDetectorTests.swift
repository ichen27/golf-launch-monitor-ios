import XCTest
@testable import SwingScope

final class FlightDetectorTests: XCTestCase {
  private let rest = Pixel(415, 266)
  private let blank = [UInt8](repeating: 90, count: 960 * 540)

  private func fixture(_ probability: Double = 0.91) throws -> FlightDetector {
    let leaf: [String: Any] = ["feature": [-1], "left": [-1], "right": [-1], "threshold": [0]]
    let classifier = leaf.merging(["value": [probability]]) { _, b in b }
    let regressor = leaf.merging(["value": [0, 0, 1]]) { _, b in b }
    let config: [String: Any] = ["schema": "dimple-flight-detector-1",
      "detector": [classifier], "refinement": [regressor]]
    return try XCTUnwrap(FlightDetector(data: JSONSerialization.data(withJSONObject: config)))
  }

  private func draw(_ x: Int, _ y: Int, radius: Int = 9, dark: Bool = false) -> [UInt8] {
    var pixels = blank
    for j in -radius...radius {
      for i in -radius...radius where i * i + j * j <= radius * radius {
        pixels[960 * (y + j) + x + i] = dark ? 16 : 235
      }
    }
    return pixels
  }

  func testRejectsMalformedOrNonTerminatingForest() throws {
    XCTAssertNil(FlightDetector(data: Data()))
    let cycle: [String: Any] = ["feature": [0], "left": [0], "right": [0],
      "threshold": [1], "value": [0.8]]
    let leaf: [String: Any] = ["feature": [-1], "left": [-1], "right": [-1],
      "threshold": [0], "value": [0, 0, 1]]
    let config: [String: Any] = ["schema": "dimple-flight-detector-1",
      "detector": [cycle], "refinement": [leaf]]
    XCTAssertNil(FlightDetector(data: try JSONSerialization.data(withJSONObject: config)))
  }

  func testDetectsSignedDiskAndRejectsStillFrame() {
    let scene = FlightDetector.Background(blank, width: 960)
    XCTAssertTrue(scene.candidates(blank).isEmpty)
    for dark in [false, true] {
      let rows = scene.candidates(draw(347, 250, dark: dark))
      XCTAssertFalse(rows.isEmpty)
      XCTAssertTrue(rows.allSatisfy { $0.center.distance(Pixel(347, 250)) < 0.1
        && $0.features.count == FlightDetector.featureCount && $0.features.allSatisfy(\.isFinite) })
    }
  }

  func testAddressSilhouetteRejectsBlankPartialOrUnrelatedImages() throws {
    let disk = draw(416, 265, radius: 10)
    let fit = try XCTUnwrap(FlightDetector.restFit(disk, center: rest, expected: 18))
    XCTAssertLessThan(fit.center.distance(Pixel(416, 265)), 1)
    XCTAssertEqual(fit.diameter, 20, accuracy: 1.5)
    XCTAssertNil(FlightDetector.restFit(blank, center: rest, expected: 18))
    XCTAssertNil(FlightDetector.restFit(disk, center: Pixel(0, 0), expected: 18))
    XCTAssertNil(FlightDetector.restFit(disk, center: rest, expected: 7))
    XCTAssertNil(FlightDetector.restFit([], center: rest, expected: 18))
    XCTAssertNil(FlightDetector.restFit(disk, center: Pixel(.nan, 0), expected: 18))
  }

  func testLateDistractorCannotSuppressEarlierLaunch() {
    func chain(start: Double, count: Int, step: Double) -> [[SwingObservation]] {
      (0..<count).map { i in
        let p = Pixel(rest.x + step * Double(i + 1), rest.y)
        return [SwingObservation(time: start + Double(i) / 240, pixel: p,
          confidence: 0.95, diameter: 18)]
      }
    }
    let launch = chain(start: 0.004, count: 3, step: -16)
    let clutter = chain(start: 0.033, count: 8, step: 12)
    let selected = FlightDetector.link(launch + clutter, rest: rest, diameter: 18)
    XCTAssertEqual(selected.map(\.time), launch.map { $0[0].time })
    XCTAssertTrue(FlightDetector.link(clutter, rest: rest, diameter: 18).isEmpty)

    // The deadline applies only to the first observation of a chain.
    let boundary = chain(start: 0.029, count: 6, step: 16)
    XCTAssertEqual(FlightDetector.link(boundary, rest: rest, diameter: 18).count, 6)
  }

  func testOutwardSamplesPreserveElapsedTimeAndRejectStaticClutter() throws {
    let detector = try fixture()
    let readout = 0.003
    let frames: [FlightDetector.Frame] = [-2, -1, 0, 1, 2, 4, 5].map { t in
      let image = t <= 0 ? blank : draw(415 - t * 16, 266 - t * 3)
      return (Double(t) / 240, image)
    }
    let observations = detector.observe(frames, rest: rest, diameter: 18, readout: readout)
    XCTAssertEqual(observations.count, 4)
    for (t, item) in zip([1, 2, 4, 5], observations) {
      let p = Pixel(415 - Double(t) * 16, 266 - Double(t) * 3)
      XCTAssertLessThan(item.pixel.distance(p), 0.1)
      XCTAssertEqual(item.time, Double(t) / 240 + readout * ((p.y + 0.5) / 540 - 0.5), accuracy: 1e-8)
      XCTAssertEqual(item.confidence, 0.91, accuracy: 1e-7)
    }
    let clutter = frames.map { ($0.time, $0.time <= 0 ? blank : frames[4].luma) }
    XCTAssertTrue(detector.observe(clutter, rest: rest, diameter: 18, readout: 0).isEmpty)
    XCTAssertTrue(detector.observe(Array(frames.dropFirst()), rest: rest, diameter: 18, readout: 0).isEmpty)
    XCTAssertTrue(detector.observe(frames.reversed(), rest: rest, diameter: 18, readout: 0).isEmpty)
  }
}
