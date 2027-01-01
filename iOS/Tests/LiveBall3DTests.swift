import CoreVideo
import XCTest
import simd

@testable import SwingScope

final class LiveBall3DTests: XCTestCase {
  func testNativeLeadPreRollReusesStorageWithoutOverwritingEarlierFrames() throws {
    let lens = LeadOptics(isUltraWide: false, width: 1920, height: 1080, fps: 240,
      fx: 677, fy: 677, cx: 479.5, cy: 269.5, focalSource: .frame, formatFOV: 70.65,
      distortionCorrection: false)
    let processor = StrikeProcessor()
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, sessionID: UUID(),
      nativeFlight: true, archiveVideo: true)
    let mat = [UInt8](repeating: 43, count: 960 * 540)
    var ball = mat
    for y in 260...280 {
      for x in 310...330 where hypot(Double(x - 320), Double(y - 270)) < 9.5 {
        ball[960 * y + x] = 228
      }
    }
    var sensor = [UInt8](repeating: 92, count: 1920 * 1080)
    var saved: StrikeCapture?
    for n in 0...84 {
      sensor[0] = UInt8(n)
      let input = n < 50 ? ball : mat
      let result = sensor.withUnsafeBufferPointer { raw in
        input.withUnsafeBufferPointer { pixels in
          processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(n) / 240, fov: lens.fieldOfView, tilt: 53, roll: 0, aim: aim,
            revision: 1, chroma: .init(bytes: raw.baseAddress!, width: 960, height: 540,
              pitch: 1920, sensorLuma: raw.baseAddress!, sensorPitch: 1920), leadOptics: lens)
        }
      }
      if let burst = result?.burst { saved = burst }
    }
    let burst = try XCTUnwrap(saved)
    XCTAssertTrue(burst.requestedLeadVideo)
    XCTAssertTrue(burst.hasNativeLead)
    XCTAssertEqual(burst.departure, 13)
    XCTAssertLessThanOrEqual(burst.frames.count, 42)
    for frame in burst.frames {
      XCTAssertEqual(frame.nativeLuma?.first, UInt8((frame.time * 240).rounded()))
    }
  }

  func testMainMeasurementNeverScoresAnIncompleteSensorWindow() throws {
    let blank = [UInt8](repeating: 33, count: 960 * 540)
    let frames: [FlightDetector.Frame] = (-6...8).map { (Double($0) / 240, blank) }
    let setup = LiveBall3D.Setup(position: .lead, measured: nil, manual: true, camera: camera(.lead), hasAim: true)
    let missing = LiveBall3D.measure(setup, event: 5, frames: frames, native: [])
    XCTAssertEqual(missing.model, LiveBall3D.mainVersion)
    XCTAssertEqual(missing.issue, "Missing 1080p Main frames near impact.")
    XCTAssertNil(missing.launch)
    let native = [Data](repeating: Data(repeating: 33, count: 1920 * 1080), count: frames.count)
    let dark = LiveBall3D.measure(setup, event: 5, frames: frames, native: native)
    XCTAssertEqual(dark.issue, "No clear 1080p view of the resting ball.")
    XCTAssertNil(dark.launch)
  }

  func testMainNativeBallUsesOriginalPixelsAndCorrectsRowTimeOnlyOnce() throws {
    let background = Data(repeating: 32, count: 1920 * 1080)
    var rest = background, flight = background
    for y in 280...320 {
      for x in 380...420 where hypot(Double(x - 400), Double(y - 300)) <= 18 {
        rest[1920 * y + x] = 225
      }
    }
    let fit = try XCTUnwrap(LiveBall3D.nativeRest(rest, center: Pixel(199, 150), expected: 18))
    XCTAssertEqual(fit.center.x, 199.75, accuracy: 0.25)
    XCTAssertEqual(fit.center.y, 149.75, accuracy: 0.25)
    XCTAssertEqual(fit.diameter, 18, accuracy: 0.35)
    for y in 285...315 {
      for x in 595...645 { flight[1920 * y + x] = 218 }
    }
    let proposal = SwingObservation(time: 0.014, pixel: Pixel(308, 150), confidence: 0.91, diameter: 15)
    func measure(_ image: Data) -> SwingObservation? {
      LiveBall3D.nativeBall(image, reference: background, seed: proposal, rest: Pixel(200, 150),
        time: 0.015, readout: 0.003)
    }
    let ball = try XCTUnwrap(measure(flight))
    XCTAssertEqual(ball.pixel.x, 309.75, accuracy: 0.05)
    XCTAssertEqual(ball.pixel.y, 149.75, accuracy: 0.05)
    XCTAssertEqual(try XCTUnwrap(ball.diameter), 15.5, accuracy: 0.1)
    XCTAssertEqual(ball.time, 0.015 + 0.003 * (300.5 / 1080 - 0.5), accuracy: 1e-9)
    XCTAssertNil(measure(background))
    XCTAssertNil(measure(flight.dropLast()))
  }

  func testLeadMainSensorPitchAndArchive() throws {
    var padded = [UInt8](repeating: 45, count: 1936 * 1080)
    padded[1920] = 99
    padded[1936] = 103
    var raw = Data()
    XCTAssertTrue(padded.withUnsafeBufferPointer { p in
      StrikeProcessor.Chroma(bytes: p.baseAddress!, width: 960, height: 540, pitch: 1920,
        sensorLuma: p.baseAddress!, sensorPitch: 1936).copyMainLuma(into: &raw)
    })
    XCTAssertEqual(raw.count, 1920 * 1080)
    XCTAssertEqual(raw[1920], 103)
    let lens = LeadOptics(isUltraWide: false, width: 1920, height: 1080, fps: 240,
      fx: 677, fy: 677, cx: 479.5, cy: 269.5, focalSource: .frame, formatFOV: 70.65,
      distortionCorrection: false)
    let preview = Data(repeating: 8, count: 960 * 540)
    let frame = StrikeCapture.Frame(time: 1, pixels: preview, optics: lens, nativeLuma: raw)
    var burst = StrikeCapture(frames: [frame], samples: [], width: 960, height: 540, fov: 70.65,
      tilt: 56, roll: 0, direction: 1, leadOptics: lens)
    XCTAssertTrue(burst.hasNativeLead)
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    try burst.save(in: root)
    burst.releaseSavedSensorPlanes()
    XCTAssertNil(burst.frames.first?.nativeLuma)
    XCTAssertEqual(burst.frames.first?.pixels, preview)
    let folder = root.appendingPathComponent(burst.id.uuidString)
    XCTAssertEqual(try Data(contentsOf: folder.appendingPathComponent("frames-1080.gray")), raw)
    XCTAssertEqual(try Data(contentsOf: folder.appendingPathComponent("frames.gray")), preview)
    let metadata = try Data(contentsOf: folder.appendingPathComponent("capture.json"))
    let json = try XCTUnwrap(JSONSerialization.jsonObject(with: metadata) as? [String: Any])
    let native = try XCTUnwrap(json["nativeLuma"] as? [String: Any])
    XCTAssertEqual(native["width"] as? Int, 1920)
    XCTAssertEqual(native["height"] as? Int, 1080)
  }

  private func camera(_ position: StereoCalibration.Position) -> Calibration {
    var c = Calibration.initial
    c.height = 1.05
    c.focal = 680
    c.tee = 0.035
    c.readout = 0.003
    if position == .behind {
      c.up = V3(-1, 0, 0)
      c.ball = Pixel(740, 269)
      c.matStart = Pixel(750, 360)
      c.target = Pixel(620, 360)
    } else {
      let tilt = (position == .lead ? 58.0 : 25.0) * .pi / 180
      c.up = V3(0, cos(tilt), -sin(tilt))
      c.ball = Pixel(350, 325)
      c.matStart = Pixel(200, 320)
      c.target = Pixel(820, 320)
    }
    return c
  }

  func testStationaryBallScaleReconstructsTeeAndBindsEnteredHeight() throws {
    let entered = camera(.lead)
    var actual = entered
    actual.height = 1.16
    let initial = try LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: entered, hasAim: true).resolve()
    let measured = try LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: actual, hasAim: true).resolve()
    let diameter = 2 * radius * actual.focal * sqrt(simd_length(measured.ray(actual.ball))) / measured.rest.z
    let scale = try XCTUnwrap(LeadRestScale.estimate(in: initial, address: actual.ball,
      sizes: [diameter + 0.1, diameter - 0.1, diameter]))
    XCTAssertEqual(scale.heightMeters, actual.height, accuracy: 1e-6)
    XCTAssertEqual(scale.manualMeters, entered.height)
    XCTAssertFalse(scale.matches(initial, address: entered.ball))
    XCTAssertTrue(scale.matches(measured, address: entered.ball))
    for sizes in [[diameter, diameter], [diameter, diameter + 1.2, diameter], [26.1, 26.1, 26.1],
      [15, 15, 15],
      [12, 12, 12], [diameter, Double.nan, diameter]] {
      XCTAssertNil(LeadRestScale.estimate(in: initial, address: entered.ball, sizes: sizes))
    }
    let check = LiveBall3D.AddressCheck(raw: entered.ball, fitted: entered.ball,
      expectedDiameter: 2 * radius * initial.fx / initial.rest.z, fittedDiameter: diameter)
    let id = UUID()
    let reading = LiveBall3D(model: LiveBall3D.mainVersion, position: .lead,
      calibration: "Manual", trialID: nil, event: 1, readout: entered.readout, space: measured,
      observations: [], airborne: nil, issue: "no read", addressCheck: check,
      weightsSHA256: String(repeating: "7", count: 64), shotID: id, restScale: scale)
    var decoded = try JSONDecoder().decode(LiveBall3D.self, from: JSONEncoder().encode(reading))
    XCTAssertNotNil(decoded.verifiedSpace(for: id, at: .lead, mount: nil, camera: entered))
    XCTAssertNil(decoded.verifiedSpace(for: id, at: .lead, mount: nil, camera: actual))
    decoded.restScale = LeadRestScale(manualMeters: entered.height, heightMeters: actual.height,
      diameters: [20, 20, 20])
    XCTAssertNil(decoded.verifiedSpace(for: id, at: .lead, mount: nil))
    decoded.restScale = nil
    XCTAssertNil(decoded.verifiedSpace(for: id, at: .lead, mount: nil, camera: entered))
    XCTAssertNotNil(decoded.verifiedSpace(for: id, at: .lead, mount: nil, camera: actual))
  }

  func testStationaryScaleNeverUsesDepartureOrFlightPixels() throws {
    var c = camera(.lead)
    c.height = 1.16
    let space = try LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: c, hasAim: true).resolve()
    let d = 2 * radius * c.focal / space.rest.z
    let check = LiveBall3D.AddressCheck(raw: c.ball, fitted: c.ball, expectedDiameter: d,
      fittedDiameter: d)
    var image = Data(repeating: 40, count: 1920 * 1080)
    for y in 610...690 {
      for x in 660...740 where hypot(Double(x) - 700.5, Double(y) - 650.5) < d {
        image[1920 * y + x] = 225
      }
    }
    let frames: [FlightDetector.Frame] = [-12, -3, -2, -1, 0, 1, 2].map { (Double($0) / 240, []) }
    var native = [Data](repeating: image, count: frames.count)
    let fit = try XCTUnwrap(LiveBall3D.stationaryScale(in: space, check: check, frames: frames, native: native))
    XCTAssertEqual(fit.diameters.count, 3)
    XCTAssertEqual(fit.heightMeters, c.height, accuracy: 0.04)
    native[0] = Data()
    XCTAssertNil(LiveBall3D.stationaryScale(in: space, check: check, frames: frames, native: native))
    native[0] = image
    for i in 3..<native.count { native[i] = Data() }
    XCTAssertEqual(LiveBall3D.stationaryScale(in: space, check: check, frames: frames, native: native)?
      .heightMeters, fit.heightMeters)
  }

  private func trial(_ position: StereoCalibration.Position) throws -> StereoTrial {
    let c = camera(position)
    var cadence = StereoCadence()
    for n in 0...144 { cadence.append(10 + Double(n) / 240) }
    return try XCTUnwrap(StereoTrial.ballCalibration(heights: Array(repeating: c.height, count: 6),
      centers: Array(repeating: c.ball, count: 6), times: (1...6).map { 10 + Double($0) / 10 },
      up: c.up, focal: c.focal * 2, cadence: cadence, position: position))
  }

  func testTrailUsesGravityAtContactWithoutChangingBallSetup() throws {
    let setup = camera(.trail)
    let tilt = 25.4 * Double.pi / 180
    let up = V3(0, cos(tilt), -sin(tilt))
    let capture = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 100,
      camera: "Main", demo: false)
    let impact = ImpactCandidate(time: 12, placement: setup, source: .departure)
    var history = Camera.TrailGravity()
    history.observe(frame: 11.98, motion: 11.955, up: setup.up)
    history.observe(frame: 12.03, motion: 12.005, up: up)
    // Repeated readings must neither replace the actual sample nor evict it.
    for i in 1...25 {
      history.observe(frame: 12.03 + Double(i) / 240, motion: 12.005, up: setup.up)
    }
    history.observe(frame: 12.23, motion: 12.205, up: setup.up)
    let shot = history.placement(for: impact, capture: capture)
    XCTAssertEqual(simd_distance(shot.up, up), 0, accuracy: 1e-10)
    XCTAssertEqual(impact.placement.up, setup.up)
    let mount = StereoCalibration(trial: try trial(.trail), position: .trail, manualHeightMeters: nil)
      .snapshot(up: shot.up, fps: 240, width: 1920, height: 1080)
      .withBall(pixel: shot.ball, teeMeters: shot.tee, radiusMeters: radius, forward: nil)
    XCTAssertEqual(try XCTUnwrap(mount.trial.gravityDriftDegrees), 0.4, accuracy: 1e-6)
    let resolved = try LiveBall3D.Setup(position: .trail, measured: mount, manual: false,
      camera: shot, hasAim: true).resolve()
    XCTAssertEqual(simd_distance(resolved.up, setup.up), 0, accuracy: 1e-10)
  }

  func testTrailRejectsStaleMotionAndPreservesOtherModes() {
    let setup = camera(.trail)
    let up = simd_normalize(setup.up + V3(0.004, 0, 0))
    var history = Camera.TrailGravity()
    func result(_ calibration: Calibration, fps: Int = 240) -> V3 {
      let event = ImpactCandidate(time: 12, placement: calibration, source: .motion)
      let capture = CaptureInfo(fps: fps, width: 1920, height: 1080, exposure: 0.001, iso: 100,
        camera: "Main", demo: false)
      return history.placement(for: event, capture: capture).up
    }
    history.observe(frame: 11.95, motion: 11.93, up: up)
    history.observe(frame: 12, motion: nil, up: up)
    history.observe(frame: 12, motion: .nan, up: up)
    history.observe(frame: 12, motion: 12, up: .zero)
    history.observe(frame: 12.4, motion: 12, up: up)
    XCTAssertEqual(result(setup), setup.up)
    history.observe(frame: 12.02, motion: 12, up: up)
    XCTAssertNotEqual(result(setup), setup.up)
    XCTAssertEqual(result(setup, fps: 120), setup.up)
    var study = setup
    study.study = StudyOptions(detector: true)
    XCTAssertEqual(result(study), setup.up)
    var foam = setup
    foam.foam = PracticeBall()
    XCTAssertEqual(result(foam), setup.up)
  }

  func testOnlyVideoRangeLumaIsExpandedForFlight() throws {
    let full = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    let video = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    let values: [UInt8] = [0, 16, 128, 201, 235, 255]
    for format in [video, full] {
      var pixel: CVPixelBuffer?
      XCTAssertEqual(CVPixelBufferCreate(nil, 1920, 1080, format, nil, &pixel), kCVReturnSuccess)
      let source = try XCTUnwrap(pixel)
      XCTAssertEqual(CVPixelBufferLockBaseAddress(source, []), kCVReturnSuccess)
      let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddressOfPlane(source, 0))
      let stride = CVPixelBufferGetBytesPerRowOfPlane(source, 0)
      for y in 0..<1080 {
        memset(bytes.advanced(by: y * stride), Int32(values[y / 180]), 1920)
      }
      CVPixelBufferUnlockBaseAddress(source, [])
      let luma = try XCTUnwrap(LiveBall3D.luma(source))
      var bands: [UInt8] = []
      for band in 0..<6 {
        let row = 90 * band + 45
        bands.append(luma[row * 960 + 480])
      }
      XCTAssertEqual(bands, format == full ? values : [0, 0, 130, 215, 255, 255])
    }
    var invalid = [UInt8](repeating: 16, count: 16)
    XCTAssertFalse(LiveBall3D.expandVideoRange(&invalid))
  }

  @MainActor func testFailedLeadEdgeCheckPreservesBothMarks() {
    let monitor = StrikeMonitor(regulation: true)
    monitor.observePose(tilt: 58, roll: 0)
    monitor.toggleAim()
    let first = CGPoint(x: 600, y: 320)
    let second = CGPoint(x: 250, y: 305)
    monitor.mark(first)
    monitor.mark(second)
    XCTAssertFalse(monitor.canCheckStrip)
    monitor.checkStrip()
    monitor.useStrip()
    XCTAssertNil(monitor.stripPreview)
    XCTAssertNotNil(monitor.stripNote)
    XCTAssertEqual(monitor.firstMark, first)
    XCTAssertEqual(monitor.target, second)
    XCTAssertEqual(monitor.direction, -1)
    monitor.cancelStrip()
    XCTAssertNil(monitor.stripNote)
  }

  func testSetupChecksTheSameAimAsLiveMeasurement() throws {
    for position in [StereoCalibration.Position.behind, .trail, .lead] {
      var c = camera(position)
      XCTAssertNoThrow(try LiveBall3D.checkAim(c))
      c.target = try XCTUnwrap(c.matStart)
      XCTAssertThrowsError(try LiveBall3D.checkAim(c))
    }
  }

  func testAllPositionsResolveMeasuredAndExplicitManualInSameBasis() throws {
    for position in [StereoCalibration.Position.behind, .trail, .lead] {
      let c = camera(position)
      var mount = StereoCalibration(trial: try trial(position), position: position, manualHeightMeters: nil)
        .snapshot(up: c.up, fps: 240, width: 1920, height: 1080)
        .withBall(pixel: c.ball, teeMeters: c.tee, radiusMeters: radius, forward: nil)
      let measured = LiveBall3D.Setup(position: position, measured: mount, manual: false, camera: c, hasAim: true)
      let manual = LiveBall3D.Setup(position: position, measured: nil, manual: true, camera: c, hasAim: true)
      let a = try measured.resolve(), b = try manual.resolve()
      XCTAssertEqual(simd_distance(a.rest, b.rest), 0, accuracy: 1e-8)
      XCTAssertEqual(simd_distance(try XCTUnwrap(a.forward), try XCTUnwrap(b.forward)), 0, accuracy: 1e-8)
      XCTAssertEqual(try XCTUnwrap(a.world(a.rest)).z, radius + c.tee, accuracy: 1e-8)
      let updated = Pixel(c.ball.x + 0.5, c.ball.y - 0.75)
      let refined = try measured.resolve(refined: updated)
      XCTAssertEqual(try XCTUnwrap(refined.project(refined.rest)).distance(updated), 0, accuracy: 1e-8)
      XCTAssertEqual(simd_dot(refined.origin, refined.up), -c.height, accuracy: 1e-8)
      XCTAssertEqual(try XCTUnwrap(a.project(a.rest)).distance(c.ball), 0, accuracy: 1e-8)
      mount.invalidate("Camera moved.")
      let stale = LiveBall3D.Setup(position: position, measured: mount, manual: false, camera: c, hasAim: true)
      XCTAssertThrowsError(try stale.resolve())
    }
  }

  func testNoSyntheticAimAndNoImplicitManualHeight() throws {
    let c = camera(.trail)
    for (manual, aim) in [(false, true), (true, false)] {
      let setup = LiveBall3D.Setup(position: .trail, measured: nil, manual: manual, camera: c, hasAim: aim)
      XCTAssertThrowsError(try setup.resolve())
    }
    var short = c
    short.target = Pixel(202, 320)
    let setup = LiveBall3D.Setup(position: .trail, measured: nil, manual: true, camera: short, hasAim: true)
    XCTAssertThrowsError(try setup.resolve())
  }

  func testBallTapUsesGroundDirectlyUnderElevatedCenter() throws {
    var c = camera(.trail)
    c.matStart = c.ball
    let space = try LiveBall3D.Setup(position: .trail, measured: nil, manual: true,
      camera: c, hasAim: true).resolve()
    let ray = space.ray(c.target)
    let target = ray * (-space.height / simd_dot(ray, space.up))
    XCTAssertEqual(try XCTUnwrap(space.world(target)).y, 0, accuracy: 1e-8)
  }

  func testNoReadRetainsCameraAndCannotAcquireSpinOrProjection() throws {
    let setup = LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: camera(.lead), hasAim: true)
    let reading = LiveBall3D.measure(setup, event: 1, frames: [])
    let data = try JSONEncoder().encode(reading.analysis(times: [1], spin: reading.estimatedSpin))
    let restored = try XCTUnwrap(JSONDecoder().decode(Analysis.self, from: data).live3D)
    XCTAssertEqual(restored.calibration, "Manual")
    XCTAssertNotNil(restored.space)
    XCTAssertNotNil(restored.issue)
    XCTAssertNil(restored.launch)
    XCTAssertNil(restored.estimatedSpin.rpm)
    XCTAssertNil(restored.projection(spin: .init(source: .estimated, rpm: 2300, axisDegrees: 0, reason: "")))
  }

  func testBothSideWindowsRequireContinuousStableFreshSamples() throws {
    for position in [StereoCalibration.Position.trail, .lead] {
      let c = camera(position)
      var window = SideBallWindow()
      var cadence = StereoCadence()
      var result: StereoTrial?
      for n in 0...240 {
        let time = Double(n) / 240
        cadence.append(time)
        guard n % 24 == 0 else { continue }
        let reading = BallProbeReading(height: n < 120 ? 1.25 : c.height,
          center: c.ball, time: time, up: c.up, focal: c.focal * 2, cadence: cadence)
        result = window.observe(reading, at: c.ball, position: position, now: time + 0.02)
        if n < 240 { XCTAssertNil(result) }
        if n == 240 {
          XCTAssertNil(window.observe(reading, at: c.ball, position: position, now: time + 1))
        }
      }
      let verified = try XCTUnwrap(result)
      XCTAssertEqual(verified.position, position)
      XCTAssertEqual(try XCTUnwrap(verified.candidateMeters), c.height, accuracy: 1e-8)
    }
  }
}

extension LiveBall3DTests {
  // A geometrically valid flight is deliberately attached to a saved no-read.
  // Review must retain the original decision even when a new fit would work.
  private func example(lens: LeadOptics? = nil) throws -> (Calibration, SwingSpace, [SwingObservation], AirborneTrack) {
    let position: StereoCalibration.Position = lens == nil ? .trail : .lead
    var c = camera(position)
    if let lens { c.focal = lens.fx }
    let space = try LiveBall3D.Setup(position: position, measured: nil, manual: true,
      camera: c, hasAim: true, leadOptics: lens).resolve()
    let forward = try XCTUnwrap(space.forward)
    let v = 21 * forward + 6 * space.up
    var observations = [SwingObservation]()
    for i in 1...15 {
      let t = Double(i) / 240
      let p = space.rest + v * t - (4.903325 * t * t) * space.up
      let measured = try XCTUnwrap(space.project(p))
      observations.append(.init(time: t, pixel: measured, confidence: 0.95,
        diameter: 2 * radius * space.fx / p.z))
    }
    let fit = try XCTUnwrap(AirborneTrack.fit(observations, in: space))
    return (c, space, observations, fit)
  }

  func testManualReplayHasNoInventedTrialOrSecondFit() throws {
    let (_, space, observations, _) = try example()
    let id = UUID()
    let reading = LiveBall3D(model: LiveBall3D.version, position: .trail, calibration: "Manual",
      trialID: nil, event: 0.92, readout: 0.003, space: space, observations: observations,
      airborne: nil, issue: "Time uncertain", weightsSHA256: "example", shotID: id)
    XCTAssertNil(reading.verifiedSpace(for: UUID(), at: .trail, mount: nil))
    XCTAssertNil(reading.verifiedSpace(for: id, at: .behind, mount: nil))
    let valid = try XCTUnwrap(reading.verifiedSpace(for: id, at: .trail, mount: nil))
    let input = SwingInputs(id: id, club: "7 iron", live: reading, heads: [])
    let original = SwingReconstruction.combine(input, frames: SwingFrames(), space: valid)
    let report = try JSONDecoder().decode(SwingReconstruction.self, from: JSONEncoder().encode(original))
    XCTAssertEqual(report.shotID, id)
    XCTAssertNil(report.trialID)
    XCTAssertEqual(report.conventions["calibrationSource"], "manual")
    XCTAssertEqual(report.eventSeconds, reading.event)
    XCTAssertEqual(report.rowReadoutSeconds, reading.readout)
    XCTAssertEqual(report.weightsSHA256, "example")
    XCTAssertEqual(report.flightIssue, reading.issue)
    XCTAssertEqual(report.ballObservations.count, observations.count)
    XCTAssertNil(report.airborne)
    XCTAssertNil(report.launchMPH)
    XCTAssertTrue(report.notes.contains("Time uncertain"))
  }

  func testOnlyMatchingNativeMeasurementCanScore() throws {
    let (c, space, observations, fit) = try example()
    let id = UUID()
    let reading = LiveBall3D(model: LiveBall3D.version, position: .trail, calibration: "Manual",
      trialID: nil, event: 0.92, readout: c.readout, space: space, observations: observations,
      airborne: fit, issue: nil, shotID: id)
    let spin = SpinReading(source: .estimated, rpm: 4100, axisDegrees: -1, reason: "Test spin")
    let flight = try XCTUnwrap(reading.projection(spin: spin))
    let capture = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.0002,
      iso: 250, camera: "Main", demo: false)
    var shot = Shot(id: id, calibration: c, capture: capture, reference: Reference(club: "7 iron"),
      analysis: reading.analysis(times: observations.map { $0.time + reading.event }, spin: spin),
      rangeFlight: flight)
    let restored = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
    XCTAssertEqual(try XCTUnwrap(restored.launchForPlay).speed, hypot(21, 6) / 0.44704, accuracy: 0.05)
    var changed = c
    changed.height += 0.05
    XCTAssertNil(Shot(id: id, calibration: changed, capture: capture, reference: shot.reference,
      analysis: shot.analysis, rangeFlight: flight).launchForPlay)
    changed = c
    changed.target = Pixel(780, 420)
    XCTAssertNil(Shot(id: id, calibration: changed, capture: capture, reference: shot.reference,
      analysis: shot.analysis, rangeFlight: flight).launchForPlay)
    shot.id = UUID()
    XCTAssertNil(shot.launchForPlay)
    shot.id = id
    shot.impactCamera = .lead
    XCTAssertNil(shot.launchForPlay)
    shot.impactCamera = nil
    shot.analysis?.live3D = LiveBall3D.measure(.init(position: .trail, measured: nil,
      manual: true, camera: c, hasAim: true), event: reading.event, frames: [], shotID: id)
    XCTAssertNil(shot.launchForPlay, "The stale launch and projection cannot override a no-read")
  }
}

extension LiveBall3DTests {
  /// Drive the app's installed model from pixels, including the independent
  /// address check and the saved-shot validation. This is an idealized
  /// pinhole fixture, not a measurement of accuracy on a phone.
  func testUltraWideRequiresTemporalWeightsAndOriginalLensOnReplay() throws {
    var c = camera(.lead)
    c.focal = 360
    func optics(_ x: Double) -> LeadOptics {
      LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240, fx: 360, fy: 361,
        cx: x, cy: 267, focalSource: .frame, formatFOV: 106.2007, distortionCorrection: true)
    }
    let k = optics(482)
    let id = UUID()
    let setup = LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: c, hasAim: true, leadOptics: k)
    var noRead = LiveBall3D.measure(setup, event: 1, frames: [], shotID: id)
    XCTAssertNotNil(noRead.issue)
    XCTAssertNil(noRead.launch)
    XCTAssertEqual(noRead.model, LiveBall3D.temporalVersion)
    XCTAssertEqual(noRead.clubObservations?.count, 0)
    XCTAssertEqual(noRead.space?.cx, k.cx)
    noRead.weightsSHA256 = nil
    XCTAssertFalse(noRead.supportsLaunch)
    noRead.weightsSHA256 = String(repeating: "a", count: 64)
    let saved = try JSONDecoder().decode(LiveBall3D.self, from: JSONEncoder().encode(noRead))
    XCTAssertNotNil(saved.verifiedSpace(for: id, at: .lead, mount: nil, camera: c))
    noRead.leadOptics = optics(490)
    XCTAssertNil(noRead.verifiedSpace(for: id, at: .lead, mount: nil, camera: c))
    noRead.leadOptics = k
    noRead.clubObservations = nil
    XCTAssertFalse(noRead.supportsLaunch)
    XCTAssertThrowsError(try LiveBall3D.Setup(position: .trail, measured: nil, manual: true,
      camera: c, hasAim: true, leadOptics: k).resolve())
  }

  func testUltraWidePlayRequiresMatchingCaptureLensAndTemporalReading() throws {
    func optics(_ center: Double) -> LeadOptics {
      LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240,
        fx: 360, fy: 360, cx: center, cy: 269, focalSource: .frame, formatFOV: 106.2,
        distortionCorrection: true)
    }
    let lens = optics(481)
    let (c, space, observations, fit) = try example(lens: lens)
    let id = UUID()
    let reading = LiveBall3D(model: LiveBall3D.temporalVersion, position: .lead,
      calibration: "Manual", trialID: nil, event: 0.92, readout: c.readout, space: space,
      observations: observations, airborne: fit, issue: nil, weightsSHA256: String(repeating: "a", count: 64),
      shotID: id, leadOptics: lens, clubObservations: [])
    let spin = SpinReading(source: .estimated, rpm: 4100, axisDegrees: -1, reason: "Test spin")
    let flight = try XCTUnwrap(reading.projection(spin: spin))
    let capture = CaptureInfo(fps: 240, width: 960, height: 540, exposure: 0.0004,
      iso: 250, camera: lens.label, demo: false, leadOptics: lens)
    var source = Shot(id: id, calibration: c, capture: capture, reference: Reference(club: "Driver"),
      analysis: reading.analysis(times: observations.map { $0.time + reading.event }, spin: spin),
      rangeFlight: flight)
    source.impactCamera = .lead
    var restored = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(source))
    XCTAssertNotNil(restored.launchForPlay)
    restored.capture.leadOptics = optics(493)
    XCTAssertNil(restored.launchForPlay)
    restored.capture.leadOptics = nil
    XCTAssertNil(restored.launchForPlay)
    restored.capture.leadOptics = lens
    restored.analysis?.live3D = nil
    XCTAssertNil(restored.launchForPlay)
    restored.capture.leadOptics = nil
    XCTAssertNil(restored.launchForPlay)
  }

  func testUltraWideReplayKeepsRawTriggerSeparateFromObservedTracks() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let k = LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240,
      fx: 360, fy: 360, cx: 481, cy: 269, focalSource: .frame, formatFOV: 106.2,
      distortionCorrection: true)
    let pixels = Data(repeating: 0, count: 960 * 540)
    let frames = (0..<8).map { StrikeCapture.Frame(time: 1 + Double($0) / 240, pixels: pixels) }
    let raw = [
      StrikeSample(x: 250, y: 320, diameter: 13, time: frames[3].time),
      StrikeSample(x: 291, y: 290, diameter: 12, time: frames[4].time),
    ]
    let event = frames[4].time
    func hit(_ x: Double, _ y: Double, _ frame: Int) -> SwingObservation {
      let offset = frames[frame].time - event + 0.003 * ((y + 0.5) / 540 - 0.5)
      return SwingObservation(time: offset, pixel: Pixel(x, y), confidence: 0.9, diameter: 12)
    }
    for observed in [false, true] {
      var burst = StrikeCapture(frames: frames, samples: raw, width: 960, height: 540,
        fov: 106.2, tilt: 45, roll: 0, direction: 1, leadOptics: k)
      burst.live3D = LiveBall3D(model: LiveBall3D.temporalVersion, position: .lead,
        calibration: "Manual", trialID: nil, event: event, readout: 0.003, space: nil,
        observations: observed ? [hit(328, 135, 5)] : [], airborne: nil, issue: "Too few frames",
        weightsSHA256: String(repeating: "a", count: 64), shotID: burst.id, leadOptics: k,
        clubObservations: observed ? [hit(167, 365, 2)] : [])
      let attempt = StrikeAttempt(burst)
      XCTAssertNil(attempt.launch)
      try burst.save(in: root, readings: attempt.readings)
      let saved = try SavedImpact.load(root.appendingPathComponent(burst.id.uuidString), name: "Strike")
      XCTAssertEqual(saved.metadata.detections.map(\.x), [250, 291])
      XCTAssertEqual(saved.metadata.estimates.clubPoints?.count, observed ? 1 : 0)
      let legacy = SavedImpact.Point(time: frames[1].time, x: 120, y: 305, diameter: nil)
      for trace in [ImpactTrace(attempt), ImpactTrace(saved, recoveredHead: [legacy])] {
        XCTAssertEqual(trace.ball.map(\.x), observed ? [250, 328] : [250])
        XCTAssertEqual(trace.ball.last?.time, frames[observed ? 5 : 3].time)
        XCTAssertEqual(trace.head.map(\.x), observed ? [167] : [])
        XCTAssertEqual(trace.head.first?.time, observed ? frames[2].time : nil)
      }
    }
  }

  func testBundledLeadTemporalUsesMeasuredOpticsOnAStationaryScene() throws {
    try XCTSkipUnless(Bundle.main.url(forResource: "LeadTemporal", withExtension: "json") != nil,
      "Supply the selected private temporal model for the device check.")
    XCTAssertNotNil(LeadTemporal.installed)
    var c = camera(.lead)
    c.focal = 360
    let k = LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240,
      fx: 360, fy: 360, cx: 481, cy: 269, focalSource: .frame, formatFOV: 106.2,
      distortionCorrection: true)
    let setup = LiveBall3D.Setup(position: .lead, measured: nil, manual: true,
      camera: c, hasAim: true, leadOptics: k)
    let mat = [UInt8](repeating: 68, count: 960 * 540)
    let frames: [FlightDetector.Frame] = (-12...24).map { (Double($0) / 240, mat) }
    let id = UUID()
    let shot = LiveBall3D.measure(setup, event: 1, frames: frames, shotID: id)
    XCTAssertTrue(shot.supportsLaunch)
    XCTAssertNotNil(shot.verifiedSpace(for: id, at: .lead, mount: nil, camera: c))
    XCTAssertNil(shot.launch)
    XCTAssertTrue(shot.observations.isEmpty)
    XCTAssertEqual(shot.clubObservations?.count, 0)
    XCTAssertEqual(shot.weightsSHA256, LeadTemporal.fingerprint)
  }

  func testBundledBallDetectorThroughSavedLaunchInEveryPosition() throws {
    try XCTSkipUnless(Bundle.main.url(forResource: "FlightDetector", withExtension: "json") != nil,
      "Supply the private flight detector for the device build check.")
    XCTAssertNotNil(FlightDetector.installed)
    let fingerprint = try XCTUnwrap(FlightDetector.fingerprint)
    for view in [StereoCalibration.Position.behind, .trail, .lead] {
      var c = camera(view)
      c.readout = 0
      let mount = StereoCalibration(trial: try trial(view), position: view, manualHeightMeters: nil)
        .snapshot(up: c.up, fps: 240, width: 1920, height: 1080)
        .withBall(pixel: c.ball, teeMeters: c.tee, radiusMeters: radius, forward: nil)
      let setup = LiveBall3D.Setup(position: view, measured: mount, manual: false, camera: c, hasAim: true)
      let space = try setup.resolve()
      let forward = try XCTUnwrap(space.forward)
      let speed = 26.0, loft = 22.0 * Double.pi / 180
      let velocity = speed * (forward * cos(loft) + space.up * sin(loft))
      func image(at time: Double) throws -> [UInt8] {
        let t = max(0, time)
        let center = space.rest + velocity * t - space.up * (4.903325 * t * t)
        let pixel = try XCTUnwrap(space.project(center))
        let r = space.fx * radius / center.z
        var luma = [UInt8](repeating: 75, count: 960 * 540)
        let left = max(0, Int(floor(pixel.x - r)) - 1), top = max(0, Int(floor(pixel.y - r)) - 1)
        let right = min(960, Int(ceil(pixel.x + r)) + 2), bottom = min(540, Int(ceil(pixel.y + r)) + 2)
        guard left < right, top < bottom else { return luma }
        for y in top..<bottom {
          for x in left..<right {
            let edge = r - hypot(Double(x) - pixel.x, Double(y) - pixel.y)
            luma[960 * y + x] = UInt8(75 + 155 * min(1, max(0, edge + 0.5)))
          }
        }
        return luma
      }
      let burst: [FlightDetector.Frame] = try (-3...24).map { tick in
        let time = Double(tick) / 240
        return (time, try image(at: time))
      }
      let id = UUID()
      let result = LiveBall3D.measure(setup, event: 1, frames: burst, shotID: id)
      let data = try JSONEncoder().encode(result)
      let saved = try JSONDecoder().decode(LiveBall3D.self, from: data)
      let status = "\(view), \(saved.observations.count) observations, \(saved.issue ?? "resolved")"
      XCTAssertEqual(saved.weightsSHA256, fingerprint)
      XCTAssertNotNil(saved.verifiedSpace(for: id, at: view, mount: mount), status)
      XCTAssertNil(saved.verifiedSpace(for: UUID(), at: view, mount: mount))
      XCTAssertNotNil(saved.addressCheck, status)
      XCTAssertGreaterThanOrEqual(saved.observations.count, 4, status)
      if let launch = saved.launch {
        XCTAssertEqual(launch.mph, speed / 0.44704, accuracy: 3, status)
        XCTAssertEqual(launch.elevation, 22, accuracy: 1.5, status)
        XCTAssertEqual(launch.direction, 0, accuracy: 1.5, status)
      } else {
        XCTFail(status)
      }
      let still = burst.map { ($0.time, burst[0].luma) }
      let noRead = LiveBall3D.measure(setup, event: 1, frames: still, shotID: UUID())
      XCTAssertNil(noRead.launch)
      XCTAssertNotNil(noRead.issue)
    }
  }
}
