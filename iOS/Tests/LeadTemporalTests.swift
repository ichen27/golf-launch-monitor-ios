import XCTest
@testable import SwingScope

final class LeadTemporalTests: XCTestCase {
  private func fixture(_ kind: Int, schema: String = "dimple-lead-temporal-1",
    directional: Bool = false) throws -> Data {
    func layer(_ inputs: Int, _ outputs: Int, _ indices: [Int] = []) -> [String: [Double]] {
      var weights = [Double](repeating: 0, count: inputs * outputs)
      for index in indices { weights[index] = 1 }
      return ["weights": weights, "bias": [Double](repeating: 0, count: outputs)]
    }
    // Each temporal window reads its first channel into the first hidden unit.
    var out = layer(32, 8, [32 * 3])
    out["bias"]?[kind] = 5
    out["bias"]?[5] = 1
    var first = layer(64, 48, [28, 40, 52])
    if directional {
      // Accept ball only to the right and club only to the left, so
      // skipping the sensor reflection cannot satisfy the test.
      first = layer(64, 48)
      first["weights"]?[22] = kind == 1 ? 1 : -1
      out = layer(32, 8, [32 * kind])
      out["bias"]?[5] = 1
    }
    let config: [String: Any] = [
      "schema": schema, "temporal": layer(45, 12, [0]),
      "first": first, "second": layer(48, 32, [0]), "output": out,
      "ballThreshold": 0.5, "clubThreshold": 0.5,
      "mean": [Double](repeating: 0, count: 103), "scale": [Double](repeating: 1, count: 103)
    ]
    return try JSONSerialization.data(withJSONObject: config)
  }

  func testSharedConvolutionAndOutputLayout() throws {
    let net = try XCTUnwrap(LeadTemporal(data: fixture(1)))
    var row = [Double](repeating: 0, count: 103)
    row[28] = 0.25
    row[43] = 0.5
    row[58] = 0.75
    let result = try XCTUnwrap(net.predict(row))
    XCTAssertEqual(result[3], 1.5)
    XCTAssertEqual(result[1], exp(5.0) / (2 + exp(5.0)), accuracy: 1e-7)
    XCTAssertEqual(result[5], 1.0)
  }

  func testRejectsWrongInputs() throws {
    XCTAssertNil(LeadTemporal(data: Data()))
    XCTAssertNil(LeadTemporal(data: try fixture(1, schema: "wrong")))
    let net = try XCTUnwrap(LeadTemporal(data: fixture(1)))
    XCTAssertNil(net.predict([]))
    XCTAssertNil(net.predict(Array(repeating: .nan, count: 103)))
    let rest = Pixel(341, 285)
    let invalid = (0..<12).map { (time: Double($0 - 4) / 240, luma: [UInt8]()) }
    let tracks = net.observe(invalid, rest: rest, diameter: 12, readout: 0)
    XCTAssertTrue(tracks.ball.isEmpty && tracks.club.isEmpty)
  }

  func testLowContrastProposalsAreOptIn() {
    let image = [UInt8](repeating: 120, count: 80 * 80)
    let base = FlightDetector.Background(image, width: 80)
    var faint = image, dark = image
    for i in 30...40 {
      for j in 30...40 {
        faint[i * 80 + j] = 114
        dark[i * 80 + j] = 28
      }
    }
    XCTAssertTrue(base.candidates(faint).isEmpty)
    XCTAssertEqual(base.candidates(faint, temporal: true).map { $0.features[17] }, [128])
    XCTAssertEqual(base.candidates(dark).map { $0.features[17] }, [8])
    let masks = base.candidates(dark, temporal: true).map { $0.features[17] }
    XCTAssertEqual(masks.sorted(), [8, 32, 64, 128])
  }

  func testApproachingDarkClubAndRowTime() throws {
    let net = try XCTUnwrap(LeadTemporal(data: fixture(2)))
    let rest = Pixel(341, 360)
    let frames = (-9...3).map { tick -> FlightDetector.Frame in
      var luma = [UInt8](repeating: 115, count: 960 * 540)
      if (-8 ... -1).contains(tick) {
        let x = 341 + tick * 20
        for i in -4...4 {
          for j in -4...4 { luma[(360 + i) * 960 + x + j] = 25 }
        }
      }
      return (Double(tick) / 240, luma)
    }
    let tracks = net.observe(frames, rest: rest, diameter: 10, readout: 0.003)
    XCTAssertTrue(tracks.ball.isEmpty)
    XCTAssertEqual(tracks.club.count, 8)
    for (tick, p) in zip(-8 ... -1, tracks.club) {
      let t = Double(tick) / 240 + 0.003 * (360.5 / 540 - 0.5)
      XCTAssertEqual(p.time, t, accuracy: 1e-8)
      XCTAssertEqual(p.pixel.x, 341 + Double(tick * 20), accuracy: 0.01)
      XCTAssertNil(p.diameter)
    }
  }

  func testMirrorLeftwardTargetAndRestoreBothTracks() throws {
    let space = SwingSpace(fx: 360, fy: 360, cx: 480, cy: 300, up: V3(0, 1, 0),
      height: 1, origin: V3(0, -0.021335, 1.53612), radius: 0.021335,
      forward: V3(-1, 0, 0), rest: V3(0, 0, 1.53612))
    let frames = (-8...7).map { tick -> FlightDetector.Frame in
      var luma = [UInt8](repeating: 115, count: 960 * 540)
      if tick != -8 && tick != 0 {
        let x = 480 - tick * 20
        for y in 296...304 {
          for u in (x - 4)...(x + 4) { luma[960 * y + u] = tick > 0 ? 225 : 25 }
        }
      }
      return (Double(tick) / 240, luma)
    }
    for kind in [1, 2] {
      let net = try XCTUnwrap(LeadTemporal(data: fixture(kind, directional: true)))
      let result = net.observe(frames, in: space, readout: 0.003)
      let track = kind == 1 ? result.ball : result.club
      let ticks = kind == 1 ? 1...7 : -7 ... -1
      XCTAssertEqual(track.count, ticks.count)
      for (tick, p) in zip(ticks, track) {
        XCTAssertEqual(p.pixel.x, 480 - 20 * Double(tick), accuracy: 0.01)
        XCTAssertEqual(p.pixel.y, 300, accuracy: 0.01)
        let expected = Double(tick) / 240 + 0.003 * (300.5 / 540 - 0.5)
        XCTAssertEqual(p.time, expected, accuracy: 1e-8)
      }
    }
  }

  func testApproachFollowsCurvatureWithoutFillingMissingFrames() {
    let frames = (-8 ... -1).map { tick -> [SwingObservation] in
      guard tick != -3 else { return [] }
      let x = 340 + Double(tick) * 32
      let y = 330 - Double(tick * tick) * 2.2
      return [SwingObservation(time: Double(tick) / 240, pixel: Pixel(x, y), confidence: 0.9)]
    }
    let track = LeadTemporal.approach(frames, rest: Pixel(340, 330), diameter: 10)
    XCTAssertEqual(track.map(\.time), frames.flatMap { $0 }.map(\.time))
  }

  func testSplitStreakUsesObservedMidpointWithoutFillingGaps() throws {
    let net = try XCTUnwrap(LeadTemporal(data: fixture(1)))
    let frames = (-5...7).map { tick -> FlightDetector.Frame in
      var luma = [UInt8](repeating: 90, count: 960 * 540)
      if tick > 0 && tick != 4 {
        for offset in [-5, 5] {
          let x = 160 + tick * 32 + offset
          for v in 276...280 {
            for u in (x - 2)...(x + 2) { luma[v * 960 + u] = 222 }
          }
        }
      }
      return (Double(tick) / 240, luma)
    }
    let tracks = net.observe(frames, rest: Pixel(160, 278), diameter: 8, readout: 0.003)
    let ticks = [1, 2, 3, 5, 6, 7]
    XCTAssertEqual(tracks.ball.count, ticks.count)
    for (tick, hit) in zip(ticks, tracks.ball) {
      XCTAssertEqual(hit.pixel.x, 160 + Double(tick * 32), accuracy: 0.1)
      XCTAssertEqual(hit.pixel.y, 278, accuracy: 0.1)
      let time = Double(tick) / 240 + 0.003 * (278.5 / 540 - 0.5)
      XCTAssertEqual(hit.time, time, accuracy: 1e-8)
    }
  }
}
