import XCTest
import simd
@testable import SwingScope

final class StereoTrialTests: XCTestCase {
  private func cadence(fps: Double = 240, skip: Int = -1) -> StereoCadence {
    var data = StereoCadence()
    for i in 0...144 where i != skip { data.append(Double(i) / fps) }
    return data
  }

  func testPairingTimeoutPreservesCountsWithoutReportingHeight() throws {
    var stats = StereoPairingStats()
    stats.mainFrames = 60
    stats.ultraFrames = 60
    stats.matchedTimes = 2
    stats.acceptedPairs = 2
    stats.skewRejects = 15
    var trial = StereoTrial()
    trial.captureFailure = stats.timeoutMessage
    trial.pairing = stats
    let data = try JSONEncoder().encode(trial)
    let report = try JSONDecoder().decode(StereoTrial.self, from: data)
    XCTAssertTrue(report.captureFailure?.contains("2 of 3") == true)
    XCTAssertTrue(report.captureFailure?.contains("timing") == true)
    XCTAssertEqual(report.pairing?.skewRejects, 15)
    XCTAssertNil(report.candidateMeters)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("luma"))
    stats.focusWaits = 95
    XCTAssertTrue(stats.timeoutMessage.contains("adjusting"))
    stats.focusWaits = 0
    stats.motionWaits = 48
    XCTAssertTrue(stats.timeoutMessage.contains("motion"))
    stats.ultraFrames = 0
    XCTAssertTrue(stats.timeoutMessage.contains("Missing camera frames"))
  }

  func testLeadStartupDropsGetOneCompleteFreshWindow() throws {
    // 130 delivered frames over 132 intervals reproduced the 234 fps report.
    var timing = StereoHandoffTiming()
    for i in 0...132 where ![32, 76, 101].contains(i) {
      XCTAssertFalse(timing.ready(at: Double(i) / 239.49, rate: 240))
    }
    let startup = try XCTUnwrap(timing.startup)
    XCTAssertEqual(startup.frames, 130)
    XCTAssertEqual(startup.fps, 234.05, accuracy: 0.02)
    XCTAssertFalse(startup.sustained240)
    XCTAssertEqual(timing.cadence.frames, 0)
    for i in 133...265 {
      XCTAssertEqual(timing.ready(at: Double(i) / 239.49, rate: 240), i == 265)
    }
    XCTAssertEqual(timing.cadence.frames, 133)
    XCTAssertTrue(timing.cadence.sustained240)
    XCTAssertEqual(timing.cadence.fps, 239.49, accuracy: 0.001)
  }

  func testMainTimingNeverAcceptsPersistentlySlowOrCorruptStreams() {
    for (configured, delivered, tries) in [(240, 240, 1), (240, 210, 2), (120, 120, 1)] {
      var timing = StereoHandoffTiming()
      var finished = false
      for i in 0...500 {
        if timing.ready(at: Double(i) / Double(delivered), rate: configured) {
          finished = true
          break
        }
      }
      XCTAssertTrue(finished)
      XCTAssertEqual(timing.startup != nil, tries == 2)
      XCTAssertEqual(timing.cadence.sustained240, delivered == 240)
    }
    var corrupted = StereoHandoffTiming()
    for i in 0...140 { _ = corrupted.ready(at: Double(i / 2 * 2) / 240, rate: 240) }
    XCTAssertNil(corrupted.startup)
    XCTAssertFalse(corrupted.cadence.sustained240)
  }

  func testStartupAndExposureEvidenceIsOptionalAndCannotReplaceFailedTiming() throws {
    var trial = verified()
    trial.cadence = cadence(fps: 210)
    trial.startupCadence = cadence()
    trial.handoffExposureSeconds = 0.002
    trial.handoffISO = 640
    let data = try JSONEncoder().encode(trial)
    let report = try JSONDecoder().decode(StereoTrial.self, from: data)
    XCTAssertNil(report.candidateMeters)
    XCTAssertEqual(report.handoffExposureSeconds, 0.002)
    XCTAssertEqual(report.handoffISO, 640)
    XCTAssertEqual(report.startupCadence?.frames, trial.startupCadence?.frames)
    var prior = verified()
    prior.version = 7
    let old = try JSONDecoder().decode(StereoTrial.self, from: JSONEncoder().encode(prior))
    XCTAssertNil(old.startupCadence)
    XCTAssertNil(old.handoffExposureSeconds)
    XCTAssertEqual(old.candidateMeters, prior.candidateMeters)
  }

  func testObservedRateRejectsFallbackAndBadTimestamps() {
    XCTAssertTrue(cadence().sustained240)
    XCTAssertFalse(cadence(fps: 120).sustained240)
    var data = cadence()
    data.append(0.6)
    XCTAssertFalse(data.sustained240)
    var gap = cadence()
    gap.append(0.614)
    XCTAssertFalse(gap.sustained240)
    XCTAssertFalse(StereoCadence().sustained240)
  }

  func testPreviousFloorReportDecodesWithoutGridDiagnostics() throws {
    let json = #"{"heightMeters":0.9,"accepted":true,"reason":"OK","pairsUsed":3,"matches":240}"#
    let result = try JSONDecoder().decode(StereoFloorResult.self, from: Data(json.utf8))
    XCTAssertNil(result.fits)
    XCTAssertEqual(result.heightMeters, 0.9)
  }

  func testHeightNeedsStableTransferAndRejectsMovementPermanently() throws {
    let f = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1200, fy: 1200,
      cx: 960, cy: 540, pts: 0.0)
    let p = StereoPair(main: f, ultra: f, rotation: matrix_identity_double3x3,
      translation: SIMD3(0.017, 0, 0), up: SIMD3(-1, 0, 0))
    var trial = StereoTrial()
    trial.pairs = Array(repeating: .init(p), count: 3)
    trial.floor = StereoFloorResult(heightMeters: 0.91, accepted: true, reason: "Test")
    trial.highSpeed = .init(f)
    trial.configuredFPS = 240
    trial.cadence = cadence()
    trial.checkGravity(p.up)
    XCTAssertNil(trial.candidateMeters)
    trial.stillness = StereoHandoffResult(accepted: true)
    trial.handoff = StereoHandoffResult(accepted: true)
    XCTAssertEqual(trial.candidateMeters, 0.91)
    trial.sparseFloor = trial.floor
    trial.floor = StereoFloorResult(reason: "Unstable")
    XCTAssertNil(trial.candidateMeters)
    trial.floor = trial.sparseFloor
    trial.checkGravity(SIMD3(-0.99, 0, 0.1))
    trial.checkGravity(p.up)
    XCTAssertNil(trial.candidateMeters)
    let data = try JSONEncoder().encode(trial)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("luma"))
    XCTAssertTrue(try JSONDecoder().decode(StereoTrial.self, from: data).invalidated)
  }

  private func verified(_ height: Double = 0.941, up: V3 = V3(-1, 0, 0)) -> StereoTrial {
    let f = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1368, fy: 1368,
      cx: 959.5, cy: 539.5, pts: 0.0)
    let pair = StereoPair(main: f, ultra: f, rotation: matrix_identity_double3x3,
      translation: V3(0.017, 0, 0), up: up)
    var result = StereoTrial()
    result.pairs = Array(repeating: .init(pair), count: 3)
    result.floor = StereoFloorResult(heightMeters: height, accepted: true, reason: "Consistent")
    result.stillness = StereoHandoffResult(accepted: true)
    result.handoff = StereoHandoffResult(accepted: true, usedReferenceIntrinsics: true)
    result.configuredFPS = 240
    result.cadence = cadence()
    result.highSpeed = .init(f)
    result.checkGravity(up)
    return result
  }

  func testSetupSeparatesStillnessAndHighSpeedViewFromFloor() {
    let weak = "Too few reliable matches. Show more of the mat or improve lighting."
    let narrow = "Matches are too close together. Include more of the mat and its edges."
    var trial = verified()
    trial.stillness = StereoHandoffResult(reason: weak)
    trial.handoff = StereoHandoffResult(reason: narrow)
    var mount = StereoCalibration(trial: trial, position: .behind, manualHeightMeters: 1)
    let initial = trial.setupMessage(calibration: mount)
    XCTAssertTrue(initial.contains("Floor detected. Stereo height wasn’t used."))
    XCTAssertTrue(initial.contains("before switching"))
    XCTAssertTrue(initial.contains(weak))
    XCTAssertFalse(initial.contains(narrow))
    XCTAssertFalse(initial.contains("94.1 cm"))
    trial.stillness = StereoHandoffResult(accepted: true)
    mount = StereoCalibration(trial: trial, position: .behind, manualHeightMeters: 1)
    let handoff = trial.setupMessage(calibration: mount)
    XCTAssertTrue(handoff.contains("Main view at 240 fps"))
    XCTAssertTrue(handoff.contains(narrow))
    XCTAssertTrue(handoff.contains(mount.setupFailure))
    XCTAssertFalse(handoff.contains("94.1 cm"))
    XCTAssertNil(mount.heightMeters)
  }

  func testSetupExplainsFailedFloorAndCaptureWithoutReportingHeight() {
    var trial = verified()
    trial.floor = StereoFloorResult(reason: "Lighting varies across the mat.")
    let mount = StereoCalibration(trial: trial, position: .behind, manualHeightMeters: nil)
    let message = trial.setupMessage(calibration: mount)
    XCTAssertTrue(message.contains("Couldn’t verify the floor."))
    XCTAssertTrue(message.contains("Lighting varies across the mat."))
    XCTAssertFalse(message.contains("Floor detected"))
    XCTAssertFalse(message.contains("Main view at 240 fps"))
    trial.handoff = StereoHandoffResult(reason: "Main format could not be confirmed.")
    let both = trial.setupMessage(calibration: nil)
    XCTAssertTrue(both.contains("Lighting varies"))
    XCTAssertTrue(both.contains("Main format could not be confirmed."))
    trial.captureFailure = "Both rear cameras are unavailable."
    XCTAssertTrue(trial.setupMessage(calibration: nil).contains("Both rear cameras are unavailable."))
    XCTAssertFalse(trial.setupMessage(calibration: nil).contains("Lighting varies"))
  }

  func testSetupReportsRateBeforeGenericMismatchAndIgnoresNominalComparison() {
    var trial = verified()
    trial.nominalHandoff = StereoHandoffResult(reason: "Comparison only")
    var mount = StereoCalibration(trial: trial, position: .behind, manualHeightMeters: nil)
    let good = trial.setupMessage(calibration: mount)
    XCTAssertTrue(good.contains("Stereo height 94.1 cm"))
    XCTAssertFalse(good.contains("Comparison only"))
    trial.configuredFPS = 120
    trial.cadence = cadence(fps: 120)
    trial.handoff = StereoHandoffResult(reason: "Generic mismatch")
    mount = StereoCalibration(trial: trial, position: .behind, manualHeightMeters: nil)
    let slow = trial.setupMessage(calibration: mount)
    XCTAssertTrue(slow.contains("120 fps"))
    XCTAssertFalse(slow.contains("Generic mismatch"))
    XCTAssertFalse(slow.contains("94.1 cm"))
  }

  func testLivePositionAndFailedCheckKeepRawEvidence() throws {
    let down = 24.0 * Double.pi / 180
    let trial = verified(1.1, up: V3(0, -cos(down), -sin(down)))
    let trail = StereoCalibration(trial: trial, position: .trail, manualHeightMeters: nil)
    XCTAssertEqual(trail.trial.position, .trail)
    XCTAssertEqual(trail.trial.recordOnly, false)
    XCTAssertEqual(trail.heightMeters, 1.1)
    for recording in [false, true] {
      let lead = StereoCalibration(trial: trial, position: .lead, manualHeightMeters: nil,
        recordOnly: recording)
      XCTAssertNil(lead.heightMeters)
      XCTAssertTrue(lead.setupFailure.contains("45–75°"))
      let data = try JSONEncoder().encode(lead.trial)
      let report = try JSONDecoder().decode(StereoTrial.self, from: data)
      XCTAssertEqual(report.version, 8)
      XCTAssertEqual(report.position, .lead)
      XCTAssertEqual(report.recordOnly, recording)
      XCTAssertTrue(report.invalidated)
      XCTAssertNil(report.candidateMeters)
      XCTAssertEqual(report.floor?.heightMeters, 1.1)
      XCTAssertEqual(report.pairs.last?.up, trial.pairs.last?.up)
      XCTAssertEqual(report.cadence?.frames, trial.cadence?.frames)
    }
  }

  func testPositionAndCaptureModeRemainBoundToTheCheck() throws {
    let down = 52.38 * Double.pi / 180
    let trial = verified(1.2, up: V3(0, -cos(down), -sin(down)))
    for position in [StereoCalibration.Position.lead, .closeTrail] {
      let mount = StereoCalibration(trial: trial, position: position, manualHeightMeters: nil)
      XCTAssertEqual(mount.trial.position, position)
      XCTAssertEqual(mount.trial.recordOnly, false)
      XCTAssertEqual(mount.heightMeters, 1.2)
    }
    let recording = StereoCalibration(trial: trial, position: .lead, manualHeightMeters: nil,
      recordOnly: true)
    let clip = recording.snapshot(up: V3(0, cos(down), -sin(down)), fps: 240, width: 1920, height: 1080)
    let copy = try JSONDecoder().decode(StereoCalibration.self, from: JSONEncoder().encode(clip))
    XCTAssertEqual(copy.trial.id, trial.id)
    XCTAssertEqual(copy.trial.position, .lead)
    XCTAssertEqual(copy.trial.recordOnly, true)
    XCTAssertEqual(copy.heightMeters, 1.2)
    XCTAssertNil(StereoCalibration(trial: copy.trial, position: .lead, manualHeightMeters: nil).heightMeters)
    XCTAssertNil(StereoCalibration(trial: copy.trial, position: .closeTrail, manualHeightMeters: nil,
      recordOnly: true).heightMeters)
    let moved = copy.snapshot(up: V3(0, 1, 0), fps: 240, width: 1920, height: 1080)
    XCTAssertNil(moved.heightMeters)
    XCTAssertTrue(moved.trial.invalidated)
    XCTAssertEqual(moved.trial.recordOnly, true)
    XCTAssertEqual(moved.trial.position, .lead)
    XCTAssertEqual(moved.trial.floor?.heightMeters, 1.2)
    XCTAssertEqual(copy.heightMeters, 1.2)
  }

  func testPreviousReportsHaveUnknownPositionAndPurpose() throws {
    var older = verified()
    older.version = 4
    let report = try JSONDecoder().decode(StereoTrial.self, from: JSONEncoder().encode(older))
    XCTAssertNil(report.position)
    XCTAssertNil(report.recordOnly)
    XCTAssertEqual(report.candidateMeters, 0.941)
  }

  func testTrailStereoRollPreflightMatchesFloorGrid() {
    for x in [-0.25, 0.25, 0.34] {
      let up = V3(x, sqrt(1 - x * x), 0)
      XCTAssertTrue(Session.trailMountIssue(up: up, stereo: true)?.contains("Level") == true)
      XCTAssertNil(Session.trailMountIssue(up: up))
    }
    let x = 0.249
    XCTAssertNil(Session.trailMountIssue(up: V3(x, sqrt(1 - x * x), 0), stereo: true))
  }

  func testMountFreezesAtAddressAndRejectsStaleInputs() throws {
    let up = V3(-1, 0, 0)
    var live = StereoCalibration(trial: verified(), position: .behind, manualHeightMeters: 1.0668)
    let shot = live.snapshot(up: up, fps: 240, width: 1920, height: 1080)
      .withBall(pixel: Pixel(707.5, 269.5), teeMeters: 0.02, radiusMeters: radius, forward: V3(0, 0, 1))
    let address = try XCTUnwrap(shot.address)
    XCTAssertEqual(address.centerMeters.x, 0.941 - radius - 0.02, accuracy: 1e-8)
    XCTAssertEqual(address.centerMeters.z, 3 * address.centerMeters.x, accuracy: 1e-8)
    XCTAssertEqual(address.groundMeters.x, 0.941, accuracy: 1e-8)
    XCTAssertEqual(address.right, V3(0, 1, 0))
    XCTAssertNil(live.address)
    XCTAssertNil(shot.withBall(pixel: Pixel(100, 50), teeMeters: 0,
      radiusMeters: radius, forward: nil).address)
    XCTAssertNil(live.snapshot(up: up, fps: 120, width: 1920, height: 1080).heightMeters)
    XCTAssertNil(live.snapshot(up: up, fps: 240, width: 1280, height: 720).heightMeters)
    live.observe(up: V3(-0.8, 0, -0.6))
    live.observe(up: up)
    XCTAssertNil(live.heightMeters)
    XCTAssertNotNil(live.invalidationReason)
    XCTAssertEqual(shot.heightMeters, 0.941)
    XCTAssertEqual(shot.manualHeightMeters, 1.0668)
    XCTAssertEqual(shot.trial.id, live.trial.id)
    XCTAssertEqual(shot.focalPixels, 1368)
    let data = try JSONEncoder().encode(shot)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("luma"))
    XCTAssertEqual(try JSONDecoder().decode(StereoCalibration.self, from: data).address?.pixel960.x, 707.5)
  }

  func testStereoPositionAndLensChecksAreIndependentOfFloorFit() {
    var trial = verified()
    func height(_ position: StereoCalibration.Position) -> Double? {
      StereoCalibration(trial: trial, position: position, manualHeightMeters: 1).heightMeters
    }
    XCTAssertNil(height(.trail))
    trial.handoff?.usedReferenceIntrinsics = nil
    XCTAssertNil(height(.behind))
    trial.measuredIntrinsics = true
    XCTAssertEqual(height(.behind), 0.941)
    trial.cadence = cadence(fps: 120)
    XCTAssertNil(height(.behind))
    let pitch = 52.38 * Double.pi / 180
    let up = V3(0, -cos(pitch), -sin(pitch))
    trial = verified(1.9, up: up)
    XCTAssertEqual(height(.lead), 1.9)
    XCTAssertNil(height(.closeTrail))
    trial = verified(0.46, up: up)
    XCTAssertEqual(height(.closeTrail), 0.46)
    XCTAssertNil(height(.lead))
    XCTAssertNil(height(.behind))
  }

  #if targetEnvironment(simulator)
    @MainActor func testRecordOnlyStampsTheSelectedLandscapePosition() throws {
      let formats: [(FullSwingViewpoint, StereoCalibration.Position, Double)] = [
        (.lead, .lead, 58), (.rear, .trail, 18),
      ]
      let info = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 200, camera: "Test Main", demo: false)
      for (view, position, degrees) in formats {
        let recorder = FullSwingRecorder(viewpoint: view, recordOnly: true)
        recorder.prepareRecordingFixture()
        let angle = degrees * .pi / 180
        recorder.applyStereo(verified(1.2, up: V3(0, -cos(angle), -sin(angle))))
        let mount = try XCTUnwrap(recorder.stereo)
        let clip = recorder.sessionSetup(info, id: UUID(), mode: .practice)
        XCTAssertEqual(clip.capture.stereo?.trial.id, mount.trial.id)
        XCTAssertEqual(clip.capture.stereo?.trial.position, position)
        XCTAssertEqual(clip.capture.stereo?.trial.recordOnly, true)
        XCTAssertEqual(clip.capture.stereo?.heightMeters, 1.2)
      }
    }

    @MainActor func testBehindStereoFeedsEveryPlayModeAndFreezesDistinctShots() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      defaults.set(3.5, forKey: PortraitLensHeight.key)
      let camera = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults, recordOnly: true)
      camera.prepareRecordingFixture()
      let trial = verified()
      camera.applyStereo(trial)
      let demo = try XCTUnwrap(camera.info)
      XCTAssertNil(camera.sessionSetup(demo, id: UUID(), mode: .practice).capture.stereo)
      let info = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 200, camera: "Test Main", demo: false)
      let line = PortraitTargetLine(nearRaw: Pixel(785, 270), farRaw: Pixel(650, 270))
      let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
      for mode in PortraitMode.allCases {
        let setup = camera.sessionSetup(info, id: UUID(), mode: mode)
        XCTAssertEqual(setup.lensCM, 94)
        XCTAssertEqual(setup.focalPixels, 1368)
        XCTAssertEqual(setup.capture.stereo?.trial.id, trial.id)
        XCTAssertEqual(try XCTUnwrap(setup.capture.stereo?.manualHeightMeters), 1.0668, accuracy: 1e-9)
        let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0,
          zone: zone, lensReference: camera.lensReference) { _ in }
        defer { monitor.stop() }
        let first = monitor.makeClip(ball: zone.center, up: V3(-1, 0, 0), info: info, date: Date())
        let second = monitor.makeClip(ball: Pixel(737, 177), up: V3(-1, 0, 0), info: info, date: Date())
        let kept = monitor.makeClip(ball: nil, up: V3(-1, 0, 0), info: info, date: Date())
        XCTAssertNotEqual(first.id, second.id)
        XCTAssertEqual(second.capture.stereo?.trial.id, trial.id)
        XCTAssertEqual(kept.capture.stereo?.trial.id, trial.id)
        XCTAssertNil(kept.capture.stereo?.address)
        let address = try XCTUnwrap(first.capture.stereo?.address)
        XCTAssertNotNil(address.forward)
        XCTAssertNotEqual(address.centerMeters, second.capture.stereo?.address?.centerMeters)
        let stale = monitor.makeClip(ball: zone.center, up: V3(-0.8, 0, -0.6), info: info, date: Date())
        XCTAssertTrue(stale.mountChanged)
        XCTAssertNil(stale.capture.stereo?.heightMeters)
        XCTAssertNil(stale.alignment)
      }
      camera.enterHeight(try XCTUnwrap(camera.heightDisplay))
      XCTAssertEqual(camera.lensCM, 94)
      XCTAssertEqual(defaults.double(forKey: PortraitLensHeight.key), 3.5)
      camera.enterHeight("3.25")
      XCTAssertNil(camera.stereo?.heightMeters)
      XCTAssertEqual(camera.lensHeight?.feet, 3.25)
      camera.stop()
      XCTAssertNil(camera.stereo)
    }
  #endif
}

#if targetEnvironment(simulator)
  extension StereoTrial {
    /// A synthetic completed scan. Never part of the camera or shipping app.
    static func arExample(position: StereoCalibration.Position) -> StereoTrial {
      let pitch: Double
      switch position {
      case .behind: pitch = 0
      case .trail: pitch = 25
      case .lead: pitch = 58
      case .closeTrail: pitch = 52.38
      }
      let angle = pitch * Double.pi / 180
      let up = position == .behind ? V3(-1, 0, 0) : V3(0, -cos(angle), -sin(angle))
      let reference = StereoFrame(width: 1920, height: 1440, luma: [], fx: 1360, fy: 1360,
        cx: 960, cy: 720, pts: 1)
      let current = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1360, fy: 1360,
        cx: 960, cy: 540, pts: 2)
      var trial = StereoTrial()
      trial.version = 9
      trial.ar = .init(heightMeters: 0.9144, up: up,
        scanPosition: position == .closeTrail ? "trail" : position.rawValue, reference: .init(reference))
      trial.highSpeed = .init(current)
      trial.switchSeconds = 1
      trial.configuredFPS = 240
      trial.deliveredFPS = 240
      var cadence = StereoCadence()
      for i in 0...144 { cadence.append(2 + Double(i) / 240) }
      trial.cadence = cadence
      trial.handoff = StereoHandoffResult(accepted: true, texturedTiles: 48, matchedTiles: 48,
        usedReferenceIntrinsics: true)
      trial.checkGravity(up)
      return trial
    }
  }
#endif

#if targetEnvironment(simulator)
  extension StereoTrialTests {
    @MainActor func testARReferenceIsSharedOnceAndMetadataSurvives() throws {
      let image = MatScanImage(width: 1, height: 1, luma: [1],
        intrinsics: matrix_identity_float3x3, time: 8)
      let scan = MatScanSnapshot.example(position: .behind).withReference(image)
      let copy = scan
      XCTAssertTrue(scan.hasReference)
      XCTAssertEqual(copy.takeReference()?.time, 8)
      XCTAssertFalse(scan.hasReference)
      XCTAssertNil(scan.takeReference())
      XCTAssertNotNil(scan.features(up: V3(-1, 0, 0)))
    }

    func testARFullSensorToMainCropAndMovement() throws {
      // Render a 4:3 sensor, then extract the 16:9 middle rows from the
      // same stationary scene. Add sensor noise and change the exposure.
      var pixels = [UInt8](repeating: 0, count: 1920 * 1440)
      var random: UInt32 = 19
      for row in 0..<240 {
        for column in 0..<320 {
          random = random &* 1664525 &+ 1013904223
          let gray = UInt8((random >> 24) % 210) + 20
          for y in (row * 6)..<(row * 6 + 6) {
            for x in (column * 6)..<(column * 6 + 6) { pixels[y * 1920 + x] = gray }
          }
        }
      }
      let intrinsics = simd_float3x3(columns: (SIMD3(1370, 0, 0), SIMD3(0, 1370, 0), SIMD3(955, 728, 1)))
      let ar = MatScanImage(width: 1920, height: 1440, luma: pixels, intrinsics: intrinsics, time: 10)
      var main = Array(pixels[(180 * 1920)..<(1260 * 1920)])
      for i in main.indices {
        random = random &* 1664525 &+ 1013904223
        main[i] = main[i] / 2 + UInt8(random >> 27)
      }
      let angle = 58.0 * Double.pi / 180
      let up = V3(0, cos(angle), -sin(angle))
      func check(_ data: [UInt8], measured: Bool = false, focal: Double = 1355,
        rate: Int = 240, now: Double = 11, gravity: V3? = nil) -> StereoTrial {
        let frame = StereoFrame(width: 1920, height: 1080, luma: data,
          fx: measured ? 1370 : focal, fy: measured ? 1370 : focal,
          cx: measured ? 955 : 960, cy: measured ? 548 : 540, pts: 11)
        let sample = StereoProbe.Sample(frame: frame, measured: measured, cadence: cadence(fps: Double(rate)),
          up: gravity ?? V3(up.x, -up.y, up.z), rate: rate)
        return StereoCheck.analyzeAR(image: ar, position: "lead", height: 0.91,
          up: up, sample: .success(sample), now: now)
      }
      let trial = check(main)
      XCTAssertEqual(trial.candidateMeters, 0.91, trial.handoff?.reason ?? "no comparison")
      XCTAssertTrue(trial.pairs.isEmpty)
      XCTAssertNil(trial.floor)
      XCTAssertTrue(trial.isAR)
      XCTAssertEqual(trial.referenceLens?.cy, 548)
      let mount = StereoCalibration(trial: trial, position: .lead, manualHeightMeters: 1.2)
        .snapshot(up: up, fps: 240, width: 1920, height: 1080)
        .withBall(pixel: Pixel(479, 306), teeMeters: 0, radiusMeters: radius, forward: nil)
      XCTAssertEqual(mount.focalPixels, 1370)
      let json = try JSONEncoder().encode(mount)
      XCTAssertLessThan(json.count, 6500)
      XCTAssertFalse(String(decoding: json, as: UTF8.self).contains("luma"))
      let saved = try JSONDecoder().decode(StereoCalibration.self, from: json)
      XCTAssertNotNil(SwingSpace.verified(saved))
      XCTAssertEqual(check(main, measured: true).candidateMeters, 0.91)
      XCTAssertNil(check(Array(main.dropFirst(6)) + Array(main.prefix(6))).candidateMeters)
      XCTAssertNil(check(main, focal: 1200).candidateMeters)
      XCTAssertNil(check(main, now: 23).candidateMeters)
      XCTAssertNil(check(main, rate: 120).candidateMeters)
      XCTAssertNil(check(main, gravity: V3(0, -1, 0)).candidateMeters)
      XCTAssertNil(check([]).candidateMeters)
    }

    func testARUsesScannerPostureWithoutStereoGridLimits() throws {
      let roll = 18.0 * Double.pi / 180
      let tilt = 30.0 * Double.pi / 180
      let cases: [(StereoCalibration.Position, V3, V3)] = [
        (.behind, V3(-cos(roll), sin(roll), 0), V3(-0.8, 0.6, 0)),
        (.trail, V3(sin(roll) * cos(tilt), -cos(roll) * cos(tilt), -sin(tilt)), V3(0, -0.6, -0.8)),
      ]
      for (position, up, invalid) in cases {
        var trial = StereoTrial.arExample(position: position)
        let ar = try XCTUnwrap(trial.ar)
        trial.ar = .init(heightMeters: ar.heightMeters, up: up, scanPosition: ar.scanPosition, reference: ar.reference)
        let mount = StereoCalibration(trial: trial, position: position, manualHeightMeters: nil)
        XCTAssertEqual(mount.heightMeters, ar.heightMeters)
        let stereo = StereoCalibration(trial: verified(up: up), position: position, manualHeightMeters: nil)
        XCTAssertNil(stereo.heightMeters)
        trial.ar = .init(heightMeters: ar.heightMeters, up: invalid, scanPosition: ar.scanPosition, reference: ar.reference)
        XCTAssertNil(StereoCalibration(trial: trial, position: position, manualHeightMeters: nil).heightMeters)
      }
    }

    func testARCannotUseLegacyHeightOrAnotherPosition() throws {
      let failed = StereoCheck.analyzeAR(image: nil, position: "lead", height: 0.9,
        up: V3(0, 1, 0), sample: .failure(Issue("No camera")), now: 10)
      XCTAssertTrue(failed.isAR)
      XCTAssertNil(failed.candidateMeters)
      var trial = StereoTrial.arExample(position: .lead)
      XCTAssertNil(StereoCalibration(trial: trial, position: .closeTrail, manualHeightMeters: nil).heightMeters)
      trial.pairs = verified().pairs
      XCTAssertNil(trial.candidateMeters)
      trial.pairs = []
      trial.handoff?.accepted = false
      XCTAssertNil(trial.candidateMeters)
      trial.handoff?.accepted = true
      trial.version = 8
      XCTAssertNil(trial.candidateMeters)
    }
  }
#endif
