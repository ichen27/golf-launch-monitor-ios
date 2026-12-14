import CoreML
import XCTest

@testable import SwingScope

final class ClubTests: XCTestCase {
  func testVisibleEdgeNeedsMotionAndConsecutiveFrames() throws {
    let background = [UInt8](repeating: 20, count: 960 * 540)
    var frame = background
    for x in -10...10 {
      let row = 380 - Int((Double(x) / 4).rounded())
      frame[row * 960 + 490 + x] = 210
    }
    let head = Pixel(490, 386)
    XCTAssertNil(ClubTrack.edge(near: head, luma: frame, background: frame))
    XCTAssertNil(ClubTrack.edge(near: Pixel(5, 8), luma: frame, background: background))
    let edge = try XCTUnwrap(ClubTrack.edge(near: head, luma: frame, background: background))
    XCTAssertEqual(edge.tilt, 14, accuracy: 1)
    let a = ClubTrack.Sample(point: head, time: 0.1, edge: edge)
    var b = ClubTrack.Sample(point: Pixel(500, 380), time: 0.104, edge: edge)
    XCTAssertNil(ClubTrack.consistentEdges([a]).first?.edge)
    XCTAssertNil(ClubTrack.consistentEdges([a, b]).last?.edge)
    b.edge = ClubTrack.Edge(center: Pixel(500, 374), slope: edge.slope)
    XCTAssertTrue(ClubTrack.consistentEdges([a, b]).allSatisfy { $0.edge != nil })
    b.edge = ClubTrack.Edge(center: Pixel(500, 374), slope: -edge.slope)
    XCTAssertNil(ClubTrack.consistentEdges([a, b]).last?.edge)
  }

  func testLocalPeakSurvivesStrongerBackgroundMotion() {
    var frames = Array(
      repeating: [Int](repeating: 0, count: ClubTrack.width * ClubTrack.height),
      count: 24)
    for row in 5...60 {
      for col in 5...40 { frames[23][row * ClubTrack.width + col] = 200 }
    }
    for row in 40...44 {
      for col in 78...82 { frames[23][row * ClubTrack.width + col] = 40 }
    }
    let ball = Pixel(320, 168)
    let peaks = ClubTrack.candidates(frames, x0: 0, y0: 0, ball: ball)
    XCTAssertTrue(peaks.last?.contains { $0.point.distance(ball) < 5 } == true)
    XCTAssertNil(ClubTrack.bestPath(peaks, ball: ball))
  }

  func testSpeedLabelsStayInsideVideo() {
    let size = CGSize(width: 460, height: 259)
    let bounds = CGRect(origin: .zero, size: size)
    for anchor in [CGPoint.zero, CGPoint(x: 460, y: 259), CGPoint(x: 230, y: 130)] {
      for left in [true, false] {
        let rect = TrackingOverlay.labelRect(
          anchor: anchor,
          text: CGSize(width: 124, height: 16), size: size, left: left)
        XCTAssertTrue(bounds.contains(rect))
      }
    }
  }

  func testTrackRejectsStationaryAndDistractors() throws {
    let ball = Pixel(480, 380)
    let stationary = ClubTrack.Candidate(point: Pixel(475, 390), strength: 120)
    XCTAssertNil(ClubTrack.bestPath(Array(repeating: [stationary], count: 12), ball: ball))
    let expected = (1...8).map { Pixel(370 + Double($0) * 12, 420 - Double($0) * 4) }
    let motion = expected.map { [stationary, ClubTrack.Candidate(point: $0, strength: 80)] }
    let path = try XCTUnwrap(ClubTrack.bestPath(motion, ball: ball))
    XCTAssertEqual(path.first, expected.first)
    XCTAssertEqual(path.count, 8)
    XCTAssertNil(ClubTrack.bestPath(Array(motion.suffix(4)), ball: ball))
  }

  func testTrackFeaturesIgnoreBallMaterialAndRejectBadTiming() throws {
    var setup = try Assets.replay("Foam/")
    let points = (1...5).map { Pixel(320 + Double($0) * 24, 380) }
    let times = (-5...(-1)).map { Double($0) / 240 }
    let input = try ClubLab.features(points, times: times, setup: setup)
    XCTAssertEqual(input.count, 108)
    XCTAssertTrue(input.prefix(63).allSatisfy { $0 == 0 })
    XCTAssertEqual(input.last, 1)
    setup.foam?.material = .pu
    XCTAssertEqual(try ClubLab.features(points, times: times, setup: setup), input)
    XCTAssertThrowsError(try ClubLab.features(points, times: Array(times.reversed()), setup: setup))
    XCTAssertThrowsError(
      try ClubLab.features(points, times: [-0.02, -0.016, -0.012, -0.008, 0.001], setup: setup))
  }

  func testExperimentalExportContract() async throws {
    guard ClubLab.available else { throw XCTSkip("Optional model build only") }
    let net = try Assets.loadNetwork(at: ClubLab.resource("Delivery.bin"), units: .cpuOnly)
    XCTAssertEqual(
      net.modelDescription.inputDescriptionsByName["track"]?.multiArrayConstraint?.shape,
      [1, 12, 9])
    let fusion = try JSONDecoder().decode(
      Fusion.self, from: Data(contentsOf: ClubLab.resource("Fusion.json")))
    XCTAssertNil(fusion.predict([]))
    XCTAssertNil(fusion.predict(Array(repeating: Double.nan, count: 18)))
    let setup = try Assets.replay("Foam/")
    let points = (1...8).map { Pixel(260 + Double($0) * 25, 400 - Double($0) * 5) }
    let features = try ClubLab.features(
      points, times: (-8 ... -1).map { Double($0) / 240 }, setup: setup)
    let tensor = try MLMultiArray(shape: [1, 12, 9], dataType: .float32)
    for (index, x) in features.enumerated() { tensor[index] = NSNumber(value: x) }
    let output = try await net.prediction(
      from: MLDictionaryFeatureProvider(dictionary: ["track": tensor]))
    let values = try XCTUnwrap(output.featureValue(for: "delivery")?.multiArrayValue)
    XCTAssertEqual(values.count, 6)
    XCTAssertTrue((0..<6).allSatisfy { values[$0].doubleValue.isFinite })
    XCTAssertTrue((3..<6).allSatisfy { values[$0].doubleValue > 0 })
    let estimate = try XCTUnwrap(
      fusion.predict([65, 26, 8, 7, 42.6, 0, 1, 0, 0, 0, 0, 0, 62, 7, -3, 5, 4, 2]))
    XCTAssertTrue((10...210).contains(estimate.mph))
  }

  func testShortDemoAbstainsBeforeInference() async throws {
    let setup = try Assets.replay("Foam/")
    do {
      // This bundled demo begins only eight frames before contact.
      _ = try await ClubTrack.decode(
        Assets.file("Foam/Replay.mov"), ball: setup.ball, impact: 8.5 / 240)
      XCTFail("Short clips cannot establish a pre-swing background")
    } catch let error as Issue {
      XCTAssertEqual(error.message, "Too few consecutive frames before impact.")
    }
  }
}
