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

    private func arTestImage(focal: Float, cx: Float, cy: Float) -> MatScanImage {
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
      let intrinsics = simd_float3x3(columns: (SIMD3(focal, 0, 0), SIMD3(0, focal, 0), SIMD3(cx, cy, 1)))
      return MatScanImage(width: 1920, height: 1440, luma: pixels, intrinsics: intrinsics, time: 10)
    }

    private func arSample(_ images: [[UInt8]], up: V3, focal: Double, measured: Bool = false,
      rate: Int = 240, gravity: V3? = nil) -> StereoProbe.Sample {
      var timing = StereoCadence()
      for i in -144...0 { timing.append(11 + Double(i) / Double(rate)) }
      func frame(_ i: Int) -> StereoFrame {
        StereoFrame(width: 1920, height: 1080, luma: images[i], fx: focal, fy: focal,
          cx: measured ? 955 : 960, cy: measured ? 548 : 540,
          pts: 11 + Double((i - 4) * 9) / Double(rate))
      }
      var sample = StereoProbe.Sample(frame: frame(4), measured: measured, cadence: timing,
        up: gravity ?? V3(up.x, -up.y, up.z), rate: rate)
      sample.earlierFrames = (0..<4).map(frame)
      sample.earlierUps = Array(repeating: sample.up, count: 4)
      return sample
    }

    @MainActor func testARSeparatesMountedMotionFromFloorThroughReplay() throws {
      // Recreate the 0.807° difference with a fixed mount and known projection.
      var image = arTestImage(focal: 1370, cx: 955, cy: 728)
      let pixels = Array(image.luma[(180 * 1920)..<(1260 * 1920)])
      for position in [StereoCalibration.Position.behind, .lead, .trail, .closeTrail] {
        let side: MatScanPosition = position == .behind ? .behind : position == .lead ? .lead : .trail
        let pitch = position == .behind ? 17.63 : position == .lead ? 58.0 : position == .trail ? 25.0 : 52.38
        func up(_ difference: Double) -> V3 {
          let a = (pitch + difference) * .pi / 180
          return position == .behind ? V3(-cos(a), 0, -sin(a)) : V3(0, cos(a), -sin(a))
        }
        let before = up(0.807)
        image.motionTime = image.time - 0.012
        image.motionUp = before
        var sample = arSample(Array(repeating: pixels, count: 5), up: before, focal: 1355)
        sample.motionTime = sample.frame.pts
        sample.earlierMotionTimes = sample.earlierFrames.map { $0.pts }
        let trial = StereoCheck.analyzeAR(image: image, position: side.rawValue, height: 0.9144,
          up: up(0), sample: .success(sample), now: 11.1)
        XCTAssertEqual(trial.version, 11)
        XCTAssertEqual(trial.candidateMeters, 0.9144, trial.handoff?.reason ?? "no visual check")
        XCTAssertEqual(try XCTUnwrap(trial.gravityDriftDegrees), 0, accuracy: 1e-5)
        XCTAssertEqual(try XCTUnwrap(trial.arMotion?.drifts.count), 5)
        var mount = StereoCalibration(trial: trial, position: position, manualHeightMeters: nil)
          .snapshot(up: before, fps: 240, width: 1920, height: 1080)
          .withBall(pixel: Pixel(position == .behind ? 720 : 479, 306), teeMeters: 0,
            radiusMeters: radius, forward: nil)
        let saved = try JSONDecoder().decode(StereoCalibration.self, from: JSONEncoder().encode(mount))
        let space = try XCTUnwrap(SwingSpace.verified(saved))
        XCTAssertLessThan(simd_distance(space.up, up(0)), 1e-6)
        XCTAssertEqual(saved.captureUp, simd_normalize(before))
        mount.observe(up: up(1.8))
        mount.observe(up: before)
        XCTAssertNil(mount.heightMeters)
        XCTAssertNil(SwingSpace.verified(mount))

        if position == .lead {
          let scan = MatScanSnapshot.example(position: .lead).withReference(image)
          let monitor = StrikeMonitor(scan: scan)
          _ = scan.takeReference()
          monitor.observePose(tilt: pitch + 0.807, roll: 0)
          monitor.installStereo(trial)
          XCTAssertTrue(monitor.usesStereo)
          monitor.observePose(tilt: pitch + 2, roll: 0)
          XCTAssertFalse(monitor.usesStereo)
        }
      }
    }

    func testARMotionOutlierStillRequiresFiveGoodViewsAndFreshReadings() throws {
      var image = arTestImage(focal: 1370, cx: 955, cy: 728)
      let pixels = Array(image.luma[(180 * 1920)..<(1260 * 1920)])
      func sensor(_ angle: Double) -> V3 {
        let a = angle * .pi / 180
        return V3(-cos(a), 0, -sin(a))
      }
      let up = sensor(17.63)
      image.motionUp = up
      image.motionTime = image.time
      var sample = arSample(Array(repeating: pixels, count: 5), up: up, focal: 1355)
      sample.motionTime = sample.frame.pts
      sample.earlierMotionTimes = sample.earlierFrames.map { $0.pts }
      sample.earlierUps[1] = sensor(17.63 + 0.807)
      func run(_ current: StereoProbe.Sample) -> StereoTrial {
        StereoCheck.analyzeAR(image: image, position: "behind", height: 0.91, up: up,
          sample: .success(current), now: 11.03)
      }
      let good = run(sample)
      XCTAssertTrue(good.handoffPassed)
      XCTAssertEqual(try XCTUnwrap(good.arMotion?.drifts.max()), 0.807, accuracy: 0.001)
      var pan = sample
      let frame = sample.earlierFrames[1]
      pan.earlierFrames[1] = StereoFrame(width: frame.width, height: frame.height,
        luma: Array(pixels.dropFirst(6)) + Array(pixels.prefix(6)), fx: frame.fx, fy: frame.fy,
        cx: frame.cx, cy: frame.cy, pts: frame.pts)
      XCTAssertFalse(run(pan).handoffPassed)
      var tilted = sample
      tilted.earlierUps[2] = tilted.earlierUps[1]
      let rejected = run(tilted)
      XCTAssertTrue(rejected.handoff?.accepted == true, "Retain image evidence even on a motion rejection")
      XCTAssertNil(rejected.candidateMeters)
      var edited = rejected
      edited.invalidated = false
      edited.gravityDriftDegrees = 0
      XCTAssertFalse(edited.handoffPassed)
      var stale = sample
      stale.motionTime = 10
      XCTAssertNil(run(stale).candidateMeters)
      stale.earlierMotionTimes = [nil, nil, nil, nil]
      XCTAssertNil(run(stale).candidateMeters)
      image.motionTime = 9.8
      let fallback = run(sample)
      XCTAssertEqual(fallback.version, 10)
      XCTAssertTrue(fallback.handoff?.accepted == true)
      XCTAssertNil(fallback.candidateMeters)
    }

    func testARFullSensorToMainCropAndMovement() throws {
      // Render a 4:3 sensor, then extract the 16:9 middle rows from the
      // same stationary scene. Add sensor noise and change the exposure.
      let ar = arTestImage(focal: 1370, cx: 955, cy: 728)
      var random: UInt32 = 91
      var main = Array(ar.luma[(180 * 1920)..<(1260 * 1920)])
      for i in main.indices {
        random = random &* 1664525 &+ 1013904223
        main[i] = main[i] / 2 + UInt8(random >> 27)
      }
      let angle = 58.0 * Double.pi / 180
      let up = V3(0, cos(angle), -sin(angle))
      func check(_ data: [UInt8], measured: Bool = false, focal: Double = 1355,
        rate: Int = 240, now: Double = 11, gravity: V3? = nil) -> StereoTrial {
        let sample = arSample(Array(repeating: data, count: 5), up: up,
          focal: measured ? 1370 : focal, measured: measured, rate: rate, gravity: gravity)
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
      XCTAssertEqual(try XCTUnwrap(mount.focalPixels), 1370, accuracy: 1.5)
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

    func testARCorrectsMainScaleAndChecksSeparateLandmarksAcrossFrames() throws {
      // The reported camera parameters reproduce the phone's 5.85% discrepancy.
      // The true Main projection here is synthetic and independent of both.
      let ar = arTestImage(focal: 1433.81, cx: 953.883, cy: 729.432)
      let nominal = 1354.545, focal = 1371.0
      let scale = focal / 1433.81
      let cx = 960 + (953.883 - 960) * scale, cy = 540 + (729.432 - 720) * scale
      let xs = (0..<1920).map { Int((960 + (Double($0) - 960) / scale).rounded()) }
      var base = [UInt8](repeating: 100, count: 1920 * 1080)
      for y in 0..<1080 {
        let row = Int((720 + (Double(y) - 540) / scale).rounded()) * 1920
        for x in 0..<1920 where (0..<1920).contains(xs[x]) {
          base[y * 1920 + x] = ar.luma[row + xs[x]]
        }
      }
      var random: UInt32 = 73
      var images = [[UInt8]]()
      for index in 0..<5 {
        var image = base
        for i in image.indices {
          random = random &* 1664525 &+ 1013904223
          image[i] = base[i] / 2 + UInt8(index * 4) + UInt8(random >> 27)
        }
        images.append(image)
      }

      let tilt = 30.85 * Double.pi / 180
      let trail = V3(0, cos(tilt), -sin(tilt))
      let pitch = 18.89 * Double.pi / 180
      let behind = V3(-cos(pitch), 0, -sin(pitch))
      func run(_ sample: StereoProbe.Sample, _ position: StereoCalibration.Position = .trail,
        _ up: V3 = trail) -> StereoTrial {
        StereoCheck.analyzeAR(image: ar, position: position.rawValue, height: 0.8329,
          up: up, sample: .success(sample), now: 11.03)
      }

      for (position, up) in [(StereoCalibration.Position.behind, behind), (.trail, trail)] {
        let trial = run(arSample(images, up: up, focal: nominal), position, up)
        XCTAssertEqual(trial.version, 10)
        let mapping = try XCTUnwrap(trial.arMapping, trial.handoff?.reason ?? "Missing AR mapping")
        XCTAssertEqual(mapping.frameTimes.count, 5)
        XCTAssertGreaterThan(mapping.fitMatches, 0)
        XCTAssertGreaterThan(try XCTUnwrap(trial.handoff?.matchedTiles), 0)
        XCTAssertEqual(mapping.frameMatches.count, 5)
        XCTAssertEqual(mapping.frameDriftPixels.count, 5)
        XCTAssertEqual(trial.highSpeed?.fx, nominal)
        var corrupt = trial
        corrupt.arMapping?.frameMatches[0] = 0
        XCTAssertNil(corrupt.candidateMeters)
        corrupt = trial
        corrupt.arMapping?.scale = 1
        XCTAssertNil(corrupt.candidateMeters)
        corrupt = trial
        corrupt.handoff?.matchedTiles = 1
        XCTAssertNil(corrupt.candidateMeters)
        corrupt = trial
        corrupt.arMapping = nil
        XCTAssertNil(corrupt.candidateMeters)
        XCTAssertEqual(trial.ar?.heightMeters, 0.8329)
        XCTAssertEqual(trial.referenceUp, V3(up.x, -up.y, up.z))

        let pixel = Pixel(708, 382)
        // Small sensor differences are retained as evidence. They must not
        // replace the plane from the verified, stationary AR image.
        let motionUp = simd_normalize(up + V3(0, 0, 0.007))
        let mount = StereoCalibration(trial: trial, position: position, manualHeightMeters: 1.2)
          .snapshot(up: motionUp, fps: 240, width: 1920, height: 1080)
          .withBall(pixel: pixel, teeMeters: 0, radiusMeters: radius, forward: nil)
        let json = try JSONEncoder().encode(mount)
        let saved = try JSONDecoder().decode(StereoCalibration.self, from: json)
        let lens = try XCTUnwrap(saved.lens)
        XCTAssertEqual(lens.fx, focal, accuracy: 2)
        XCTAssertEqual(lens.fy, focal, accuracy: 2)
        XCTAssertEqual(lens.cx, cx, accuracy: 1.5)
        XCTAssertEqual(lens.cy, cy, accuracy: 1.5)
        let space = try XCTUnwrap(SwingSpace.verified(saved), trial.handoff?.reason ?? "Missing geometry")
        let ray = V3((2 * pixel.x + 0.5 - cx) / focal, (cy - 2 * pixel.y - 0.5) / focal, 1)
        XCTAssertLessThan(simd_distance(space.up, up), 0.00001)
        XCTAssertLessThan(simd_distance(try XCTUnwrap(saved.captureUp), motionUp), 0.00001)
        let expected = ray * ((0.8329 - radius) / -simd_dot(ray, up))
        XCTAssertLessThan(simd_distance(space.rest, expected), 0.005)
      }

      let valid = arSample(images, up: trail, focal: nominal)
      var missing = valid
      missing.earlierFrames.removeLast()
      missing.earlierUps.removeLast()
      XCTAssertNil(run(missing).candidateMeters)
      var duplicate = valid
      duplicate.earlierFrames[1] = valid.earlierFrames[0]
      XCTAssertNil(run(duplicate).candidateMeters)
      var tilted = valid
      tilted.earlierUps[1] = V3(0, -1, 0)
      XCTAssertNil(run(tilted).candidateMeters)

      // A level pan evades gravity checks. Catch motion even when the
      // first and last frames agree and the middle frame moved.
      var moved = images
      moved[2] = Array(images[2].dropFirst(6)) + Array(images[2].prefix(6))
      XCTAssertNil(run(arSample(moved, up: trail, focal: nominal)).candidateMeters)

      // Preserve every fit tile in the 8×6 grid. Shift only the other
      // half so the fitted camera cannot explain the independent landmarks.
      var inconsistent = images
      for i in inconsistent.indices {
        for y in 0..<1080 {
          for col in 0..<8 where (y / 180 + col) % 2 == 1 {
            let start = y * 1920 + col * 240
            let end = start + 234
            inconsistent[i].replaceSubrange(start..<end, with: images[i][(start + 6)..<(end + 6)])
          }
        }
      }
      let displaced = run(arSample(inconsistent, up: trail, focal: nominal))
      XCTAssertEqual(try XCTUnwrap(displaced.arMapping?.scale), scale, accuracy: 0.002)
      XCTAssertEqual(displaced.handoff?.accepted, false)
      XCTAssertNil(displaced.candidateMeters)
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
