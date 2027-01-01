import XCTest
import simd

@testable import SwingScope

final class StrikeClubTests: XCTestCase {
  private func leadReplayScene(drawHead: Bool = false, drawShaft: Bool = true,
    headLuma: UInt8 = 190) throws
    -> (StrikeCapture, [StrikeSample])
  {
    let lens = LeadOptics(isUltraWide: false, width: 1920, height: 1080, fps: 240,
      fx: 720, fy: 720, cx: 479.5, cy: 269.5, focalSource: .frame, formatFOV: 67.38,
      distortionCorrection: false)
    let forward = V3(1, 0, 0), up = V3(0, 0.5, -sqrt(0.75))
    let rest = V3(0, 0, 1.6)
    let space = SwingSpace(fx: 720, fy: 720, cx: 479.5, cy: 269.5,
      up: up, height: 1.6 * sqrt(0.75) + radius,
      origin: rest - radius * up, radius: radius, forward: forward, rest: rest)
    let event = 1 + 8.0 / 240, contact = 1 + 7.5 / 240
    let blank = Data(repeating: 44, count: 960 * 540)
    let base = Data(repeating: 44, count: 1920 * 1080)
    let d = 2 * radius * 720 / rest.z
    var observations = [SwingObservation]()
    var frames = [StrikeCapture.Frame]()
    var head = [StrikeSample]()
    for n in 0...20 {
      let t = 1 + Double(n) / 240
      var image = base
      if (2...7).contains(n) {
        let lag = contact - t
        let a = 18 * lag / 1.36, bend = 1 - cos(a)
        let along = -0.020 - 1.36 * sin(a)
        let dz = -0.008 + 0.72 * lag + 1.14 * bend
        let q = rest + along * forward - (0.56 * bend) * simd_cross(up, forward) + dz * up
        let p = try XCTUnwrap(space.project(q))
        head.append(StrikeSample(x: p.x, y: p.y, diameter: d, time: t))
        if n != 5 {
          let x = Int((p.x * 2 + 0.5).rounded()), bottom = Int(2 * p.y)
          image.withUnsafeMutableBytes { (pixels: UnsafeMutableRawBufferPointer) in
            if drawHead {
              for y in (bottom - 16)...(bottom + 16) {
                for col in (x - 27)...(x + 27) { pixels[y * 1920 + col] = headLuma }
              }
            }
            if drawShaft {
              for y in (bottom - 330)..<(bottom - 32) {
                for col in (x - 6)...(x + 6) { pixels[y * 1920 + col] = 210 }
              }
            }
          }
        }
      }
      if n > 7 && n != 11 {
        let dt = t - contact
        let ball = rest + (14 * dt) * forward + (5 * dt - 4.903325 * dt * dt) * up
        let p = try XCTUnwrap(space.project(ball))
        observations.append(SwingObservation(time: t - event, pixel: p, confidence: 1,
          diameter: 2 * radius * 720 / ball.z))
      }
      frames.append(.init(time: t, pixels: blank, optics: lens, nativeLuma: image))
    }
    let address = StrikeSample(x: 479.5, y: 269.5, diameter: d, time: frames[7].time)
    var burst = StrikeCapture(frames: frames, samples: [address], width: 960, height: 540,
      fov: lens.fieldOfView, tilt: 60, roll: 0, direction: 1, leadOptics: lens)
    let ball = Pixel(address.x, address.y)
    let fit = try XCTUnwrap(AirborneTrack.fit(observations, in: space))
    burst.live3D = LiveBall3D(model: LiveBall3D.mainVersion, position: .lead, calibration: "Manual",
      trialID: nil, event: event, readout: 0, space: space, observations: observations, airborne: fit,
      issue: nil, addressCheck: .init(raw: ball, fitted: ball, expectedDiameter: d, fittedDiameter: d),
      weightsSHA256: String(repeating: "a", count: 64), shotID: burst.id)
    return (burst, head)
  }

  func testNativeLeadReplayPreservesTimesAndFittedGaps() throws {
    let (burst, head) = try leadReplayScene()
    let fit = try XCTUnwrap(LeadReplayFit(burst: burst, head: head))
    XCTAssertEqual(fit.frames.map(\.time), burst.frames.map(\.time))
    XCTAssertEqual(try XCTUnwrap(fit.clubMPH), 18 / 0.44704, accuracy: 1)
    XCTAssertEqual(try XCTUnwrap(fit.attackDegrees), -2.29, accuracy: 1)
    XCTAssertEqual(try XCTUnwrap(fit.pathDegrees), 0, accuracy: 1)
    XCTAssertEqual(try XCTUnwrap(fit.frames[4].shaftDegrees), 90, accuracy: 1.5)
    XCTAssertNil(fit.frames[5].shaftDegrees)
    XCTAssertNotNil(fit.frames[6].clubMPH)
    XCTAssertNil(fit.frames[8].clubMPH)
    XCTAssertNil(fit.frames[7].ballMPH)
    XCTAssertNil(fit.frames[11].ballMPH)
    let start = try XCTUnwrap(fit.frames[9].ballMPH)
    let end = try XCTUnwrap(fit.frames[16].ballMPH)
    XCTAssertGreaterThan(start, end)
    let copy = try JSONDecoder().decode(LeadReplayFit.self, from: JSONEncoder().encode(fit))
    XCTAssertEqual(copy.shotID, burst.id)
    XCTAssertEqual(copy.frames[4].shaftBottom, fit.frames[4].shaftBottom)
    XCTAssertNil(LeadReplayFit(burst: burst, head: head, shotID: UUID()))
  }

  func testNativeReplayReadoutKeepsEventValuesSeparateFromLiveSamples() throws {
    let (burst, head) = try leadReplayScene()
    let fit = try XCTUnwrap(LeadReplayFit(burst: burst, head: head))
    let attempt = StrikeAttempt(burst)
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: folder) }
    var readings = attempt.readings
    readings["leadReplay"] = try JSONSerialization.jsonObject(with: JSONEncoder().encode(fit))
    try burst.save(in: folder, readings: readings)
    let url = folder.appendingPathComponent(burst.id.uuidString)
    let saved = try SavedImpact.load(url, name: "Strike")
    let (data, trace) = try saved.playback()
    XCTAssertEqual(saved.image(data, at: 5)?.width, 1920)
    XCTAssertEqual(trace.fit?.shotID, burst.id)
    XCTAssertEqual(trace.ball.count, 1 + (burst.live3D?.observations.count ?? 0))
    XCTAssertFalse(trace.ball.contains { $0.time == burst.frames[11].time })
    let pre = LeadReadout(trace, index: 4, summary: false)
    XCTAssertFalse(pre.clubHeld)
    XCTAssertNotNil(pre.club)
    XCTAssertNil(pre.attack)
    XCTAssertNil(pre.ball)
    XCTAssertNil(pre.face)
    let post = LeadReadout(trace, index: 9, summary: false)
    XCTAssertTrue(post.clubHeld)
    XCTAssertEqual(post.club, fit.clubMPH)
    XCTAssertFalse(post.ballHeld)
    XCTAssertEqual(post.ball, fit.frames[9].ballMPH)
    XCTAssertNil(LeadReadout(trace, index: 11, summary: false).ball)
    let final = LeadReadout(trace, index: try XCTUnwrap(trace.nearImpact), summary: true)
    XCTAssertEqual(final.ball, attempt.launch?.mph)
    XCTAssertTrue(final.ballHeld)
    XCTAssertEqual(final.launch, attempt.launch?.elevation)
    let mismatch = SavedImpact(id: folder.appendingPathComponent(UUID().uuidString), metadata: saved.metadata)
    let other = ImpactTrace(mismatch)
    XCTAssertNil(other.fit)
    XCTAssertNil(other.launch)
    XCTAssertTrue(other.head.isEmpty)
    XCTAssertEqual(other.ball.count, 1)
  }

  func testMatProjectionAndWideFaceOffsets() throws {
    let (burst, _) = try leadReplayScene()
    let space = try XCTUnwrap(burst.live3D?.space)
    let size = CGSize(width: 960, height: 540)
    let ground = try XCTUnwrap(LeadGround.point(space, 0, 0, in: size))
    let target = try XCTUnwrap(LeadGround.point(space, 0.1, 0, in: size))
    XCTAssertEqual(ground.x, 480, accuracy: 0.01)
    XCTAssertGreaterThan(ground.y, 270)
    XCTAssertGreaterThan(target.x, ground.x)
    XCTAssertEqual(target.y, ground.y, accuracy: 0.01)
    let lowShot = [CGPoint(x: 830, y: 282), CGPoint(x: 947, y: 291)]
    let label = LeadGround.labelBox(tip: CGPoint(x: 948, y: 270), right: true, size: size,
      trails: [lowShot])
    XCTAssertLessThan(label.maxY, 270)
    XCTAssertTrue(CGRect(origin: .zero, size: size).contains(label))
    let offset = LeadFaceFit.displacement(toe: SIMD2(1, 0), high: SIMD2(0, -1),
      residual: SIMD2(-75, 40), sigma: SIMD2(repeating: 0.1))
    XCTAssertEqual(offset.x, -75, accuracy: 0.01)
    XCTAssertEqual(offset.y, -40, accuracy: 0.01)
  }

  func testLeadShaftCannotUnlockBallOrFlight() throws {
    let (source, head) = try leadReplayScene()
    var burst = source
    let live = try XCTUnwrap(burst.live3D)
    burst.live3D = LiveBall3D(model: LiveBall3D.mainVersion, position: .lead, calibration: "Manual",
      trialID: nil, event: live.event, readout: 0, space: live.space, observations: [], airborne: nil,
      issue: "3D ball detector unavailable.", addressCheck: live.addressCheck, shotID: burst.id)
    let fit = try XCTUnwrap(LeadReplayFit(burst: burst, head: head))
    XCTAssertNotNil(fit.frames[4].shaftTop)
    XCTAssertNil(fit.impactSeconds)
    XCTAssertNil(fit.clubMPH)
    XCTAssertNil(fit.faceFit)
    XCTAssertTrue(fit.frames.allSatisfy { $0.ballMPH == nil && $0.clubMPH == nil })
    XCTAssertNil(burst.live3D?.verifiedSpace(for: burst.id, at: .lead, mount: nil))
    burst.releaseSavedSensorPlanes()
    XCTAssertNil(LeadReplayFit(burst: burst, head: head))
  }

  func testLeadRecoveryRequiresAVisibleMovingHead() throws {
    let (burst, expected) = try leadReplayScene(drawHead: true, drawShaft: false)
    let recovered = try XCTUnwrap(LeadReplayFit(burst: burst, head: []))
    XCTAssertGreaterThan(recovered.frames.compactMap(\.head).count, 2)
    let measured = try XCTUnwrap(recovered.frames[4].head)
    XCTAssertEqual(measured.x, expected[2].x, accuracy: 8)
    XCTAssertNil(recovered.frames[5].head)
    XCTAssertNil(recovered.frames[8].head)
    XCTAssertTrue(recovered.frames.allSatisfy { $0.shaftDegrees == nil })

    // A faint moving patch without an independent shaft is not a club.
    let (faint, _) = try leadReplayScene(drawHead: true, drawShaft: false, headLuma: 60)
    let shadow = try XCTUnwrap(LeadReplayFit(burst: faint, head: []))
    XCTAssertTrue(shadow.frames.allSatisfy { $0.head == nil })
    XCTAssertNil(shadow.clubMPH)
    XCTAssertNil(shadow.faceFit)
    XCTAssertNotNil(shadow.frames.compactMap(\.ballMPH).first)

    let (still, _) = try leadReplayScene(drawShaft: false)
    let empty = try XCTUnwrap(LeadReplayFit(burst: still, head: []))
    XCTAssertTrue(empty.frames.allSatisfy { $0.head == nil })
    XCTAssertNil(empty.clubMPH)
    XCTAssertNil(empty.pathDegrees)
  }

  func testLeadMainClubApproachIsMeasuredOnSensorPlane() throws {
    let lens = LeadOptics(isUltraWide: false, width: 1920, height: 1080, fps: 240,
      fx: 750, fy: 750, cx: 479.5, cy: 269.5, focalSource: .frame, formatFOV: 65.24,
      distortionCorrection: false)
    let blank = Data(repeating: 28, count: 960 * 540)
    let frames: [StrikeCapture.Frame] = (0...9).map { n in
      var sensor = Data(repeating: 28, count: 1920 * 1080)
      if (4...8).contains(n) {
        let x = 609 - 100 * (8 - n)
        for y in 504...574 {
          for col in (x - 24)...x { sensor[y * 1920 + col] = 210 }
        }
      }
      return .init(time: Double(n) / 240, pixels: blank, optics: lens, nativeLuma: sensor)
    }
    let burst = StrikeCapture(frames: frames, samples: scene().samples, width: 960, height: 540,
      fov: lens.fieldOfView, tilt: 60, roll: 0, direction: 1, leadOptics: lens)
    let track = StrikeClub.replayPoints(burst, launch: nil)
    XCTAssertGreaterThanOrEqual(track.count, 3)
    XCTAssertEqual(try XCTUnwrap(track.last).x, 304.5, accuracy: 0.01)
  }

  func testTrailExposureRejectsMissingAndBlurredFrames() {
    XCTAssertTrue(TrailImpact.usableExposure(1.0 / 6000))
    for exposure in [0, -0.1, .nan, .infinity, 1.0 / 2000] {
      XCTAssertFalse(TrailImpact.usableExposure(exposure))
    }
  }

  func testTrailCalibrationChecksDimensionsAndBounds() throws {
    let features = [Double](repeating: 2.0, count: 34)
    func model(column: Int = 0, scale: Double = 0.5) -> TrailFit.Regression {
      .init(columns: [column], vector: false, center: [0.5], scale: [scale],
        bias: [Double](repeating: 1, count: 8),
        weights: [[Double]](repeating: [2], count: 8))
    }
    XCTAssertEqual(try XCTUnwrap(model().evaluate(features)).first, 6)
    let spin = TrailFit.Regression(
      columns: [0], vector: true, center: [0], scale: [1],
      bias: [0, 0, 0, 0, 0, 0, 4, -3], weights: [[Double]](repeating: [0], count: 8))
    let result = try XCTUnwrap(spin.evaluate(features))
    XCTAssertEqual(result[6], 10, accuracy: 1e-6)
    XCTAssertEqual(result[7], -36.869898, accuracy: 1e-6)
    XCTAssertNil(model(column: -1).evaluate(features))
    XCTAssertNil(model(column: 34).evaluate(features))
    XCTAssertNil(model(scale: 0).evaluate(features))
    XCTAssertNil(model().evaluate(Array(features.dropLast())))
    XCTAssertNil(model().evaluate([Double](repeating: .nan, count: 34)))
  }

  // Rasterize a 100 × 32 mm club with a narrow shaft on a horizontal plane.
  // Include a 3 ms top-to-bottom sensor sweep at 240 fps.
  private func scene(
    direction: Double = 1, framesVisible: Int = 8, wobble: Bool = false, arc: Bool = false,
    roll: Double = 0
  )
    -> StrikeCapture
  {
    let speed = 30.0
    let path = 4.0 * .pi / 180
    let offset = 0.015
    let s = sin(Double.pi / 3)
    let tx = -direction * 0.4
    let cr = cos(roll * .pi / 180)
    let sr = sin(roll * .pi / 180)
    let center = 479.5 + 400 * tx * cr
    let ball = StrikeSample(
      x: center, y: 269.5 + 400 * tx * sr,
      diameter: 400 * 0.04267 * pow(1 + pow(tx / 1.875, 2), 0.25),
      time: 8.0 / 240)
    var frames = [StrikeCapture.Frame]()
    for index in 0...9 {
      let time = Double(index) / 240
      var image = Data(repeating: 78, count: 960 * 540)
      if index > 8 - framesVisible && index <= 8 {
        let face = (wobble && index.isMultiple(of: 2) ? 10.0 : -5.0) * .pi / 180
        let cf = cos(face)
        let sf = sin(face)
        image.withUnsafeMutableBytes { (luma: UnsafeMutableRawBufferPointer) in
          for row in 180...325 {
            let t = time - 8.5 / 240 + (Double(row) - 269.5) * 0.003 / 540
            let q = arc ? t * t : 0
            let x = -0.021335 * cf + offset * sf + speed * t * cos(path) - 180 * q
            let y = -0.021335 * sf - offset * cf + speed * t * sin(path) - 220 * q
            for col in 0..<960 {
              let px = Double(col) - 479.5
              let py = Double(row) - 269.5
              let v = (py * cr - px * sr) / 750
              let depth = 1.875 * s / (s + 0.5 * v)
              let dx = direction * ((px * cr + py * sr) * depth / 750 - tx) - x
              let dy = direction * v * depth / s - y
              let a = dx * cf + dy * sf
              let b = dy * cf - dx * sf
              if (-0.032...0).contains(a), abs(b) < 0.05 {
                luma[row * 960 + col] = direction > 0 ? 201 : 26
              } else if abs(a + 0.014) < 0.004, (-0.13 ... -0.04).contains(b) {
                luma[row * 960 + col] = 195
              }
            }
          }
        }
      }
      frames.append(.init(time: time, pixels: image))
    }
    return StrikeCapture(
      frames: frames, samples: [ball], width: 960, height: 540,
      fov: 360 * atan(480.0 / 750) / .pi, tilt: 60, roll: roll, direction: direction)
  }

  func testProjectedApproachAndSignedOffsetWithoutLaunch() throws {
    for direction in [1.0, -1.0] {
      let result = try XCTUnwrap(StrikeClub.detect(scene(direction: direction), launch: nil))
      XCTAssertEqual(result.speedMPS, 30, accuracy: 1)
      XCTAssertEqual(result.pathDeg, 4, accuracy: 2)
      XCTAssertEqual(try XCTUnwrap(result.faceDeg), -5, accuracy: 2)
      XCTAssertEqual(try XCTUnwrap(result.lateralMM), 15, accuracy: 4)
      XCTAssertGreaterThanOrEqual(result.points.count, 3)
      XCTAssertEqual(result.points.last?.time, 8.0 / 240)
    }
  }

  func testFoamImpactKeepsImageEvidenceWithoutAClubEstimate() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    for close in [false, true] {
      var capture = scene(direction: close ? 1 : -1)
      capture.close = close
      capture.foam = PracticeBall(grams: 7)
      let attempt = StrikeAttempt(capture)
      XCTAssertNil(attempt.club)
      XCTAssertNil(attempt.launch)
      XCTAssertNil(attempt.readings["clubSpeedMPS"])
      XCTAssertGreaterThanOrEqual(attempt.replayHead.count, 3)
      XCTAssertEqual(attempt.replayHead.last?.time, capture.samples.first?.time)
      try capture.save(in: root.appendingPathComponent(close ? "Horizontal Close" : "Strike"),
                       readings: attempt.readings)
      let saved = try XCTUnwrap(SavedImpact.list(in: root).items.first {
        $0.id.lastPathComponent == capture.id.uuidString
      })
      let replay = ImpactTrace(saved)
      XCTAssertTrue(saved.recoveredHead(in: try saved.frames()).isEmpty)
      XCTAssertEqual(replay.head.map(\.time), attempt.replayHead.map(\.time))
      XCTAssertEqual(replay.head.map(\.x), attempt.replayHead.map(\.x))
      XCTAssertEqual(replay.head.map(\.y), attempt.replayHead.map(\.y))
      XCTAssertTrue(replay.visible(replay.ball, at: 7).isEmpty)
      XCTAssertEqual(replay.visible(replay.head, at: 8).count, replay.head.count)
      XCTAssertTrue(replay.visible(replay.head, at: 0).isEmpty)
      XCTAssertEqual(replay.lastObservation, 8)
    }
    var empty = scene(framesVisible: 0)
    empty.foam = PracticeBall(grams: 7)
    XCTAssertTrue(StrikeAttempt(empty).replayHead.isEmpty)
    XCTAssertNil(StrikeAttempt(empty).readings["clubPoints"])
  }

  func testLegacyImpactCanRecoverOnlyObservedHeadPositionsWithoutRewritingFiles() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    for visible in [true, false] {
      var burst = scene(framesVisible: visible ? 8 : 0)
      burst.foam = PracticeBall(grams: 7)
      try burst.save(in: root.appendingPathComponent("Strike"))
      let saved = try XCTUnwrap(SavedImpact.list(in: root).items.first {
        $0.id.lastPathComponent == burst.id.uuidString
      })
      let url = saved.id.appendingPathComponent("capture.json")
      let json = try Data(contentsOf: url)
      let data = try saved.frames()
      XCTAssertNil(saved.metadata.estimates.clubPoints)
      XCTAssertTrue(saved.recoveredHead(in: data.dropLast()).isEmpty)
      let points = saved.recoveredHead(in: data)
      if visible {
        XCTAssertGreaterThanOrEqual(points.count, 3)
        XCTAssertEqual(points.last?.time, burst.samples.first?.time)
      } else {
        XCTAssertTrue(points.isEmpty)
      }
      XCTAssertEqual(ImpactTrace(saved, recoveredHead: points).head.map(\.time), points.map(\.time))
      XCTAssertNil(saved.metadata.estimates.clubSpeedMPS)
      XCTAssertEqual(try Data(contentsOf: url), json)
      XCTAssertEqual(try saved.frames(), data)
    }
  }

  func testSignedRollPreservesClubPath() throws {
    for roll in [-1.5, 1.5] {
      let result = try XCTUnwrap(StrikeClub.detect(scene(roll: roll), launch: nil))
      XCTAssertEqual(result.pathDeg, 4, accuracy: 1.5)
    }
  }

  func testCurvedApproachUsesVelocityAtImpact() throws {
    let launch = StrikeLaunch(
      speedMPS: 40, elevationDeg: 17, azimuthDeg: -3, impactSeconds: 8.5 / 240,
      medianPixelError: 0)
    let result = try XCTUnwrap(StrikeClub.detect(scene(arc: true), launch: launch))
    XCTAssertEqual(result.speedMPS, 30, accuracy: 1)
    XCTAssertEqual(result.pathDeg, 4, accuracy: 2)
  }

  func testTooFewFramesAndStillMatDoNotReportAClub() {
    XCTAssertNil(StrikeClub.detect(scene(framesVisible: 2), launch: nil))
    XCTAssertNil(StrikeClub.detect(scene(framesVisible: 0), launch: nil))
  }

  func testClubImageCropsAndOutOfDomainFallback() throws {
    let shot = scene()
    let head = try XCTUnwrap(StrikeClub.detect(shot, launch: nil))
    let pixels = try XCTUnwrap(StrikeClubML.input(shot, head))
    XCTAssertEqual(pixels.count, 3072)
    for offset in stride(from: 0, to: pixels.count, by: 1024) {
      let channel = pixels[offset..<(offset + 1024)]
      XCTAssertEqual(channel.reduce(0, +), 0, accuracy: 0.001)
      XCTAssertGreaterThan(channel.max() ?? 0, 1)
    }
    XCTAssertNil(StrikeClubML.refine(shot, nil, nil))
    let reversed = scene(direction: -1)
    let fallback = try XCTUnwrap(StrikeClub.detect(reversed, launch: nil))
    XCTAssertNil(StrikeClubML.input(reversed, fallback))
    let result = try XCTUnwrap(StrikeClubML.refine(reversed, fallback, nil))
    XCTAssertEqual(result.pathDeg, fallback.pathDeg)
    XCTAssertNil(result.woodProbability)
    XCTAssertNil(result.imageConfidence)
  }

  func testUnstableEdgeAnglesSuppressFaceAndContact() throws {
    let result = try XCTUnwrap(StrikeClub.detect(scene(wobble: true), launch: nil))
    XCTAssertNil(result.faceDeg)
    XCTAssertNil(result.lateralMM)
  }
}
