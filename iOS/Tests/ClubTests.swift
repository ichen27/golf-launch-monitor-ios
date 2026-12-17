import CoreML
import SwiftUI
import XCTest
import simd

@testable import SwingScope

final class ClubTests: XCTestCase {
  @MainActor
  func testReplayHidesFutureTrailsOnPlayAndRewind() throws {
    let times = [0.11, 0.12, 0.13, 0.14, 0.15]
    let track = times.enumerated().map { i, t in
      Detection(pixel: Pixel(480, 300 - Double(i) * 40), diameter: 10, time: t, probability: 1)
    }
    let launch = Launch(
      mph: 45, elevation: 30, direction: 2, impactSeconds: 0.1, medianPixelError: 0.7)
    let analysis = Analysis(times: times, track: track, launch: launch, status: "Test")
    let trace = try XCTUnwrap(CameraTrace(analysis, setup: .initial, fps: 100))
    let samples = [
      ClubTrack.Sample(point: Pixel(300, 360), time: 0.08),
      ClubTrack.Sample(point: Pixel(320, 360), time: 0.084),
    ]
    let club = ClubReplay(samples: samples, reading: nil, failure: nil)

    func render(_ time: Double, ball: CameraTrace?, club: ClubReplay?) throws -> Data {
      let overlay = TrackingOverlay(trace: ball, club: club, time: time)
        .frame(width: 480, height: 270).background(Color.black)
      return try XCTUnwrap(ImageRenderer(content: overlay).uiImage?.pngData())
    }

    let blank = try render(0, ball: nil, club: nil)
    XCTAssertEqual(try render(0, ball: trace, club: club), blank)
    let beforeImpact = try render(0.095, ball: trace, club: club)
    XCTAssertNotEqual(beforeImpact, blank)
    XCTAssertEqual(beforeImpact, try render(0.095, ball: nil, club: club))
    XCTAssertNotEqual(try render(0.12, ball: trace, club: club), beforeImpact)
    XCTAssertEqual(try render(0.07, ball: trace, club: club), blank)
  }

  func testPartialTrailReplayKeepsDetectionsWithoutAnAssumedLaunch() throws {
    var setup = Calibration.initial
    setup.readout = 0.003
    let times = [0.21, 0.214, 0.218]
    let detections = times.enumerated().map { i, t in
      Detection(pixel: Pixel(455 + Double(i) * 20, 404.5), diameter: 14,
                time: t + setup.readout * 0.25, probability: 1)
    }
    var analysis = Analysis(times: times, track: detections, launch: nil, status: "No reliable flight")
    XCTAssertNil(CameraTrace(analysis, setup: setup, fps: 240))
    let trace = try XCTUnwrap(CameraTrace(analysis, setup: setup, fps: 240, includeUnfitted: true))
    XCTAssertNil(trace.speed)
    XCTAssertEqual(trace.samples.map(\.point), detections.map(\.pixel))
    XCTAssertEqual(trace.visible(at: 0.214).count, 2)
    XCTAssertEqual(trace.visible(at: 0.209).count, 0)
    analysis.times.removeLast()
    XCTAssertNil(CameraTrace(analysis, setup: setup, fps: 240, includeUnfitted: true))
  }

  @MainActor
  func testHorizontalShaftAppearsOnlyOnObservedFrame() throws {
    let head = ClubTrack.Sample(point: Pixel(360, 300), time: 0.5)
    var withShaft = head
    withShaft.shaft = (Pixel(425, 125), Pixel(365, 287))
    func render(_ sample: ClubTrack.Sample, time: Double) throws -> Data {
      let club = ClubReplay(samples: [sample], reading: nil, failure: nil)
      let overlay = TrackingOverlay(trace: nil, club: club, time: time)
        .frame(width: 480, height: 270).background(Color.black)
      return try XCTUnwrap(ImageRenderer(content: overlay).uiImage?.pngData())
    }
    XCTAssertNotEqual(try render(head, time: 0.5), try render(withShaft, time: 0.5))
    XCTAssertEqual(try render(head, time: 0.51), try render(withShaft, time: 0.51))
    withShaft.interpolated = true
    var interpolated = head
    interpolated.interpolated = true
    XCTAssertEqual(try render(interpolated, time: 0.5), try render(withShaft, time: 0.5))
  }

  func testShaftReplayRejectsAbruptChangesAndIsolatedEdgesWithoutLosingHeads() {
    func sample(_ index: Int, _ degrees: Double) -> ClubTrack.Sample {
      let angle = degrees * .pi / 180
      let head = Pixel(200 + Double(index), 300)
      let top = Pixel(head.x - 90 * sin(angle), head.y - 90 * cos(angle))
      return ClubTrack.Sample(point: head, time: Double(index) / 240, shaft: (top, head))
    }
    let shots = [sample(0, -28), sample(1, 5), sample(2, -15), sample(3, -10), sample(4, -6),
                 sample(6, 0), sample(7, 3)]
    let kept = ClubTrack.consistentShafts(shots)
    XCTAssertEqual(kept.map(\.point), shots.map(\.point))
    XCTAssertEqual(kept.map { $0.shaft != nil }, [false, false, true, true, true, false, false])
    var gap = Array(shots[2...4])
    gap[1].interpolated = true
    XCTAssertTrue(ClubTrack.consistentShafts(gap).allSatisfy { $0.shaft == nil })
    let split = [sample(0, 56), sample(1, 67), sample(2, 35), sample(3, 40)]
    XCTAssertTrue(ClubTrack.consistentShafts(split).allSatisfy { $0.shaft == nil })
  }

  func testGapFillRequiresTwoRealEndpointsAndShortSpan() throws {
    let edge = ClubTrack.Edge(center: Pixel(10, 20), slope: 0.2)
    let a = ClubTrack.Sample(point: Pixel(10, 20), time: 1, edge: edge)
    let b = ClubTrack.Sample(point: Pixel(40, 80), time: 1.012, edge: edge)
    let gap = ClubTrack.bridge(a, b, times: [1.004, 1.008])
    XCTAssertEqual(gap.count, 2)
    XCTAssertEqual(gap[0].point.x, 20, accuracy: 0.001)
    XCTAssertEqual(gap[1].point.y, 60, accuracy: 0.001)
    XCTAssertTrue(gap.allSatisfy { $0.interpolated && $0.edge == nil })
    XCTAssertTrue(ClubTrack.bridge(a, b, times: [1.02]).isEmpty)
    XCTAssertTrue(ClubTrack.bridge(a, b, times: [1.003, 1.006, 1.009]).isEmpty)
    let late = ClubTrack.Sample(point: b.point, time: 1.05)
    XCTAssertTrue(ClubTrack.bridge(a, late, times: [1.004]).isEmpty)
    let away = ClubTrack.Sample(point: b.point, time: 1.01, takeaway: true)
    XCTAssertTrue(ClubTrack.bridge(a, away, times: [1.004]).isEmpty)
  }

  func testFollowThroughRequiresCorroborationAndStopsAtOcclusion() {
    let samples = (0..<15).map { i in
      let point = Pixel(500 + Double(i) * 4, 390 - Double(i) * 10)
      let visible = i < 5 || i > 12
      let edge = visible ? ClubTrack.Edge(center: point, slope: -0.25) : nil
      return ClubTrack.Sample(point: point, time: Double(i) / 240, edge: edge)
    }
    let result = ClubTrack.supported(samples, through: samples[1].time)
    XCTAssertEqual(result.count, 5)
    XCTAssertEqual(result.last?.time, samples[4].time)
  }

  func testDarkHeadAgainstBrightFloorAndBallExclusion() throws {
    let background = [UInt8](repeating: 180, count: 960 * 540)
    var frame = background
    let point = Pixel(500, 340)
    for y in 338...342 {
      for x in 490...510 { frame[y * 960 + x] = 30 }
    }
    let head = ClubTrack.movingHead(
      near: point, search: 6, luma: frame,
      background: background, avoid: nil)
    XCTAssertNotNil(head)
    let edge = try XCTUnwrap(ClubTrack.movingEdge(near: point, luma: frame, background: background))
    XCTAssertEqual(edge.tilt, 0, accuracy: 7.2)
    XCTAssertNil(
      ClubTrack.movingHead(
        near: point, search: 6, luma: background,
        background: background, avoid: nil))
    frame = background
    for y in 335...345 {
      for x in 495...505 { frame[y * 960 + x] = 20 }
    }
    XCTAssertNil(
      ClubTrack.movingHead(
        near: point, search: 6, luma: frame,
        background: background, avoid: point))
  }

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
    // A frame captured just before impact can still expose the club row too late.
    let near = [-0.018, -0.014, -0.010, -0.006, -0.0005]
    var slowSensor = setup
    slowSensor.readout = 1.0 / 240
    XCTAssertThrowsError(try ClubLab.features(points, times: near, setup: slowSensor))
    slowSensor.readout = 0
    XCTAssertNoThrow(try ClubLab.features(points, times: near, setup: slowSensor))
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
    XCTAssertFalse(FileManager.default.fileExists(atPath: ClubLab.resource("Fusion.json").path))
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

extension ClubTests {
  func testFoamMidpointMatchesPythonAndRefitsTiltedFlight() throws {
    var setup = try Assets.replay("Foam/")
    setup.foam = PracticeBall(grams: 7)
    let pose = try setup.solve()
    let shot = FoamBurst(ball: try XCTUnwrap(setup.foam), rpm: 4500, tilt: 15)
    let pitch = 23 * Double.pi / 180
    let yaw = 5 * Double.pi / 180
    let velocity = V3(cos(yaw) * cos(pitch), sin(yaw) * cos(pitch), sin(pitch)) * (90 * 0.44704)
    let times = (1...24).map { Double($0) / 240 }
    let path = shot.positions(velocity, times: times)
    // flight.simulate([90,23,5,4500,15], FoamAir(7,42.6), 1/960, trace)
    let expected = V3(3.3331479891, 0.3195349994, 1.4877803654)
    XCTAssertLessThan(simd_length(path[23] - expected), 1e-8)
    let track = zip(times, path).map { t, offset in
      let p = pose.center + pose.forward * offset.x + pose.right * offset.y + pose.up * offset.z
      return Detection(
        pixel: setup.project(p), diameter: 2 * setup.ballRadius * setup.focal / p.z,
        time: t + 0.1, probability: 1)
    }
    let launch = try XCTUnwrap(Estimator.fitFoam(track, setup, rpm: 4500, tilt: 15))
    XCTAssertEqual(launch.mph, 90, accuracy: 0.05)
    XCTAssertEqual(launch.direction, 5, accuracy: 0.05)
    XCTAssertEqual(launch.elevation, 23, accuracy: 0.05)
    XCTAssertEqual(launch.impactSeconds, 0.1, accuracy: 0.0001)
    let spin = SpinReading(source: .optical, rpm: 4500, axisDegrees: 15, reason: "fixture")
    let delivery = [80.0, 2, -3, 4, 2, 2]
    let refit = try XCTUnwrap(
      ClubLab.refit(
        track, setup: setup, original: launch, spin: spin,
        delivery: delivery))
    XCTAssertTrue(refit.optical)
    let short = Array(track.prefix(12))
    let assumed = try XCTUnwrap(
      ClubLab.refit(
        short, setup: setup, original: launch,
        spin: nil, delivery: delivery))
    XCTAssertFalse(assumed.optical)
    var light = setup
    light.foam?.grams = 3
    let view = try light.solve()
    let low = FoamBurst(ball: try XCTUnwrap(light.foam), rpm: 200, tilt: 0)
    let thin = low.positions(V3(50, 0, 7), times: times)
    let ambiguous = zip(times, thin).map { t, offset in
      let p = view.center + view.forward * offset.x + view.right * offset.y + view.up * offset.z
      return Detection(
        pixel: light.project(p), diameter: 2 * light.ballRadius * light.focal / p.z,
        time: t + 0.1, probability: 1)
    }
    XCTAssertNotNil(Estimator.fitFoam(ambiguous, light, rpm: 200, tilt: 0))
    XCTAssertNil(Estimator.stableFoamFit(ambiguous, light))
    XCTAssertNil(
      ClubLab.refit(
        track, setup: setup, original: launch, spin: nil,
        delivery: [80, 2, -3, 9, 2, 2]))
    let other = Launch(
      mph: 90, elevation: 23, direction: 5, impactSeconds: 0.15, medianPixelError: 0)
    XCTAssertNil(
      ClubLab.refit(
        track, setup: setup, original: other, spin: spin,
        delivery: delivery))
    XCTAssertNil(Estimator.fitFoam(track, setup, rpm: .nan, tilt: 15))
    XCTAssertNil(Estimator.fitFoam(track, setup, rpm: 4000, tilt: .infinity))
    setup.foam = nil
    XCTAssertNil(Estimator.fitFoam(track, setup, rpm: 4000, tilt: 0))
  }
}

extension ClubTests {
  func testSlowApproachNeedsSustainedMovementAndLowUncertainty() {
    let ball = Pixel(480, 380)
    let frames = (0..<12).map { i in
      [ClubTrack.Candidate(point: Pixel(480, 404 - Double(i / 2) * 4), strength: 45)]
    }
    XCTAssertEqual(ClubTrack.bestPath(frames, ball: ball)?.count, 12)
    XCTAssertNil(ClubTrack.bestPath(Array(frames.suffix(7)), ball: ball))
    func chip(_ count: Int, _ error: Double) -> RegulationProjection.LaunchState? {
      ClubImpact.launch(club: "SW", delivery: .init(speed: 10, path: 1, attack: -3,
        speedError: error, count: count), elevation: 32, direction: 0)
    }
    XCTAssertNotNil(chip(10, 2))
    XCTAssertNil(chip(7, 2))
    XCTAssertNil(chip(10, 4))
  }
}
