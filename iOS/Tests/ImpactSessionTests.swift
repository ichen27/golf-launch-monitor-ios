import Foundation
import simd
import XCTest

@testable import SwingScope

final class ImpactSessionTests: XCTestCase {
  private func fixture(_ session: RoundRecord, close: Bool = false) -> StrikeCapture {
    let image = Data(repeating: 0, count: 960 * 540)
    let frames = (0..<6).map { StrikeCapture.Frame(
      time: Double($0) / 240, pixels: image, exposure: 1 / 6000) }
    return StrikeCapture(frames: frames, samples: [], width: 960, height: 540,
      fov: 62, tilt: close ? StrikeCapture.closeTilt : 58, roll: 0, direction: 1,
      close: close, club: "7 iron", sessionID: session.id)
  }

  private func stereoTrial(_ burst: StrikeCapture) -> StereoTrial {
    let main = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1370, fy: 1370,
      cx: 960, cy: 540, pts: 1)
    let ultra = StereoFrame(width: 1920, height: 1080, luma: [], fx: 730, fy: 730,
      cx: 960, cy: 540, pts: 1.003)
    let up = burst.sensorUp
    let pair = StereoPair(main: main, ultra: ultra, rotation: matrix_identity_double3x3,
      translation: SIMD3(0.0177, 0, 0), up: V3(up.x, -up.y, up.z))
    var trial = StereoTrial()
    trial.pairs = Array(repeating: .init(pair), count: 3)
    trial.floor = StereoFloorResult(heightMeters: burst.close ? 1.193 : 1.657, accepted: true,
      reason: "Synthetic floor")
    trial.highSpeed = .init(main)
    trial.configuredFPS = 240
    trial.measuredIntrinsics = true
    var cadence = StereoCadence()
    for i in 0...144 { cadence.append(Double(i) / 240) }
    trial.cadence = cadence
    trial.stillness = StereoHandoffResult(accepted: true)
    trial.handoff = StereoHandoffResult(accepted: true)
    trial.checkGravity(pair.up)
    return trial
  }

  func testStereoImpactGeometrySurvivesNoReadArchive() async throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    for close in [false, true] {
      let round = RoundRecord(.shotLab, camera: close ? .closeTrail : .lead)
      var burst = fixture(round, close: close)
      let trial = stereoTrial(burst)
      var calibration = StereoCalibration(trial: trial, position: close ? .closeTrail : .lead,
        manualHeightMeters: close ? nil : 1.60)
      let height = try XCTUnwrap(calibration.heightMeters)
      burst.placement = .init(lensCM: close ? 120 : 160, teeMM: 16,
        first: close ? nil : Pixel(300, 270), second: close ? nil : Pixel(620, 270))
      let aim = StrikeProcessor.Aim(x: 400, y: 305, direction: 1, zoneRadius: 84,
        placement: burst.placement, stereoID: trial.id)
      func ground() -> StrikeGround? {
        StrikeGround(aim: aim, fov: burst.fov, tilt: burst.tilt, roll: 0, close: close, stereo: calibration)
      }
      XCTAssertEqual(try XCTUnwrap(ground()).calibration.height, height, accuracy: 1e-9)
      XCTAssertEqual(try XCTUnwrap(ground()).calibration.focal, 685)
      XCTAssertNil(StrikeGround.frozenStereo(calibration, burst: burst)?.address)
      burst.samples = [.init(x: 385, y: 312, diameter: 19, time: burst.frames[1].time)]
      burst.stereo = StrikeGround.frozenStereo(calibration, burst: burst)
      calibration.invalidate("Camera stopped")
      XCTAssertNil(ground(), "An armed aim cannot fall back to manual geometry after movement")
      let attempt = StrikeAttempt(burst)
      try burst.save(in: root.appendingPathComponent(close ? "Horizontal Close" : "Strike"),
        readings: attempt.readings)
      var shot = try attempt.sessionShot(in: round)
      shot.roundID = round.id
      shot.mapID = round.mapID
      let archived = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
      let evidence = try XCTUnwrap(archived.capture.stereo)
      XCTAssertEqual(evidence.trial.id, trial.id)
      XCTAssertEqual(archived.calibration.height, height, accuracy: 1e-9)
      XCTAssertEqual(archived.calibration.focal, 685)
      XCTAssertNil(archived.launchForPlay)
      let address = try XCTUnwrap(evidence.address)
      XCTAssertEqual(address.pixel960, Pixel(385, 312))
      XCTAssertEqual(address.teeMeters, 0.016, accuracy: 1e-9)
      XCTAssertEqual(simd_dot(address.groundMeters, burst.sensorUp), -height, accuracy: 1e-8)
      XCTAssertEqual(address.forward == nil, close, "The fixed Close yaw is not a measured target")
      let item = try SavedImpact.linked(to: archived, root: root)
      let metadata = item.metadata
      let input = try SwingInputs.impact(item, data: item.frames(), mount: evidence)
      XCTAssertEqual(input.id, archived.id)
      XCTAssertEqual(input.balls.first?.pixel, address.pixel960)
      let space = try XCTUnwrap(SwingSpace.verified(evidence))
      let report = SwingReconstruction.combine(input, frames: SwingFrames(), space: space)
      XCTAssertNil(report.airborne)
      XCTAssertEqual(report.target == nil, close)
      let source = SwingSource.burst(item)
      try JSONEncoder().encode(report).write(to: source.output, options: .atomic)
      XCTAssertEqual(source.read()?.trialID, trial.id)
      let resolved = try await source.resolve()
      XCTAssertEqual(resolved.shotID, archived.id)
      try FileManager.default.removeItem(at: item.id.appendingPathComponent("frames.gray"))
      XCTAssertNil(source.read(), "Missing source frames must invalidate a cached report.")
      XCTAssertEqual(metadata.stereo?.trial.id, trial.id)
      XCTAssertEqual(metadata.stereo?.address?.pixel960, address.pixel960)
      XCTAssertEqual(metadata.lensCM, Int((height * 100).rounded()))
      XCTAssertEqual(metadata.teeMM, 16)
      XCTAssertEqual(metadata.matAimPixels?.count, close ? nil : 2)
    }
  }

  @MainActor func testImpactStereoCannotRestoreAfterMovementOrRestart() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let monitor = StrikeMonitor(defaults: defaults)
    let trial = stereoTrial(fixture(RoundRecord(.shotLab, camera: .lead)))
    monitor.installStereo(trial)
    XCTAssertTrue(monitor.usesStereo)
    XCTAssertTrue(monitor.hasHeight)
    XCTAssertNil(SideLensHeight.load(.lead, defaults: defaults))
    monitor.observePose(tilt: 58, roll: 0)
    monitor.toggleAim()
    monitor.mark(CGPoint(x: 320, y: 270))
    monitor.mark(CGPoint(x: 610, y: 270))
    XCTAssertNotNil(monitor.target)
    monitor.observePose(tilt: 60, roll: 0)
    monitor.observePose(tilt: 58, roll: 0)
    XCTAssertFalse(monitor.usesStereo)
    XCTAssertTrue(monitor.needsStereo)
    XCTAssertNil(monitor.target)
    XCTAssertFalse(monitor.canStart)
    monitor.installStereo(trial)
    monitor.observePose(tilt: .nan, roll: 0)
    XCTAssertFalse(monitor.usesStereo)
    XCTAssertFalse(monitor.canStart)
    monitor.installStereo(trial)
    monitor.stop()
    XCTAssertFalse(monitor.usesStereo)
    XCTAssertFalse(monitor.hasHeight)
    XCTAssertNil(SideLensHeight.load(.lead, defaults: defaults))
  }

  @MainActor func testRejectedStereoRetainsEvidenceWithManualHeight() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let manual = try XCTUnwrap(SideLensHeight("5", position: .lead))
    manual.save(.lead, defaults: defaults)
    let monitor = StrikeMonitor(defaults: defaults)
    let room = RoundRecord(.shotLab, camera: .lead)
    var burst = fixture(room)
    var trial = stereoTrial(burst)
    var slow = trial
    slow.configuredFPS = 120
    monitor.installStereo(slow)
    XCTAssertTrue(monitor.needsStereo)
    XCTAssertNil(monitor.stereo?.heightMeters)
    XCTAssertTrue(monitor.stereoIssue?.contains("120 fps") == true)
    trial.handoff = StereoHandoffResult(accepted: false)
    monitor.installStereo(trial)
    XCTAssertTrue(monitor.needsStereo)
    monitor.observePose(tilt: 32, roll: 0)
    XCTAssertNotNil(monitor.mountIssue)
    XCTAssertEqual(monitor.setupIssue, monitor.mountIssue)
    monitor.observePose(tilt: 58, roll: 0)
    XCTAssertTrue(monitor.setupIssue?.contains("Retry stereo") == true)
    monitor.useManualHeight()
    XCTAssertFalse(monitor.needsStereo)
    XCTAssertEqual(monitor.lensHeight, manual)
    XCTAssertEqual(SideLensHeight.load(.lead, defaults: defaults), manual)
    burst.placement = .init(lensCM: monitor.lensCM, teeMM: 0, first: nil, second: nil)
    burst.stereo = StrikeGround.frozenStereo(monitor.stereo, burst: burst)
    let shot = try StrikeAttempt(burst).sessionShot(in: room)
    XCTAssertEqual(shot.capture.stereo?.trial.id, trial.id)
    XCTAssertNil(shot.capture.stereo?.heightMeters)
    XCTAssertEqual(shot.calibration.height, Double(manual.centimeters) / 100, accuracy: 1e-9)
  }

  #if targetEnvironment(simulator)
    @MainActor func testVerifiedARImpactSavesGroundAndSuppliesReplayForBothMounts() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      let original = try XCTUnwrap(SideLensHeight("5", position: .lead))
      original.save(.lead, defaults: defaults)
      let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
      defer { try? FileManager.default.removeItem(at: root) }
      for close in [false, true] {
        let room = RoundRecord(.shotLab, camera: close ? .closeTrail : .lead)
        var burst = fixture(room, close: close)
        let pitch = Float(burst.tilt) * .pi / 180
        let camera = simd_float4x4(columns: (
          SIMD4(1, 0, 0, 0), SIMD4(0, cos(pitch), -sin(pitch), 0),
          SIMD4(0, sin(pitch), cos(pitch), 0), SIMD4(0, 0.9144, 0, 1)))
        let scan = try XCTUnwrap(MatScanSnapshot(
          camera: camera, a: SIMD3(0, 0, -2), position: close ? .trail : .lead))
        let monitor = StrikeMonitor(close: close, defaults: defaults, scan: close ? scan : nil)
        if !close {
          var failed = stereoTrial(burst)
          failed.handoff = StereoHandoffResult(accepted: false)
          monitor.installStereo(failed)
          XCTAssertTrue(monitor.needsStereo)
          monitor.acceptMatScan(scan)
        }
        let trial = StereoTrial.arExample(position: close ? .closeTrail : .lead)
        monitor.installStereo(trial)
        let mount = try XCTUnwrap(monitor.stereo)
        XCTAssertTrue(monitor.usesStereo)
        XCTAssertEqual(monitor.effectiveHeightCM, 91.44, accuracy: 0.0001)
        XCTAssertEqual(monitor.lensCM, close ? 120 : original.centimeters)
        XCTAssertEqual(SideLensHeight.load(.lead, defaults: defaults), original)
        burst.placement = .init(lensCM: monitor.lensCM, teeMM: 0,
          first: close ? nil : Pixel(300, 270), second: close ? nil : Pixel(620, 270))
        burst.samples = [.init(x: 385, y: 312, diameter: 19, time: burst.frames[1].time)]
        burst.groundScan = try XCTUnwrap(scan.features(up: burst.sensorUp))
        burst.stereo = StrikeGround.frozenStereo(mount, burst: burst)
        monitor.observePose(tilt: burst.tilt + 2, roll: 0)
        monitor.observePose(tilt: burst.tilt, roll: 0)
        XCTAssertFalse(monitor.usesStereo)
        let attempt = StrikeAttempt(burst)
        try burst.save(in: root.appendingPathComponent(close ? "Horizontal Close" : "Strike"),
          readings: attempt.readings)
        var shot = try attempt.sessionShot(in: room)
        shot.roundID = room.id
        shot.mapID = room.mapID
        let item = try SavedImpact.linked(to: shot, root: root)
        let saved = try XCTUnwrap(item.metadata.stereo)
        XCTAssertEqual(shot.capture.groundScan, burst.groundScan)
        XCTAssertEqual(item.metadata.groundScan, burst.groundScan)
        XCTAssertTrue(saved.trial.isAR)
        XCTAssertTrue(saved.trial.pairs.isEmpty)
        XCTAssertEqual(saved.trial.id, trial.id)
        XCTAssertEqual(shot.calibration.height, scan.heightMeters, accuracy: 1e-6)
        XCTAssertEqual(shot.calibration.focal, try XCTUnwrap(saved.focalPixels) / 2)
        XCTAssertNil(shot.launchForPlay)
        let space = try XCTUnwrap(SwingSpace.verified(saved))
        let input = try SwingInputs.impact(item, data: item.frames(), mount: saved)
        let report = SwingReconstruction.combine(input, frames: SwingFrames(), space: space)
        XCTAssertEqual(report.trialID, trial.id)
        XCTAssertEqual(report.target == nil, close)
      }
    }

    @MainActor func testImpactARCannotApplyAfterFailureMovementOrReuse() throws {
      let scan = MatScanSnapshot.example(position: .lead)
      let trial = StereoTrial.arExample(position: .lead)
      let monitor = StrikeMonitor(scan: scan)
      monitor.observePose(tilt: 60, roll: 0)
      monitor.observePose(tilt: 58, roll: 0)
      monitor.installStereo(trial)
      XCTAssertFalse(monitor.usesStereo)
      monitor.acceptMatScan(scan)
      var rejected = trial
      rejected.handoff = StereoHandoffResult(accepted: false)
      monitor.installStereo(rejected)
      XCTAssertFalse(monitor.usesStereo)
      XCTAssertTrue(monitor.needsStereo)
      monitor.useManualHeight()
      XCTAssertFalse(monitor.needsStereo)
      monitor.installStereo(trial)
      XCTAssertFalse(monitor.usesStereo, "A failed scan cannot be promoted by a late result")
      monitor.acceptMatScan(.example(position: .trail))
      monitor.installStereo(trial)
      XCTAssertFalse(monitor.usesStereo)
      monitor.acceptMatScan(scan)
      monitor.stop()
      monitor.installStereo(trial)
      XCTAssertFalse(monitor.usesStereo)
    }

    func testTrailGroundScanExpiresWithCameraAndRound() throws {
      let state = Session(golferID: UUID())
      let info = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 100, camera: "Test", demo: false)
      let pitch = 25.0 * .pi / 180
      let up = V3(0, cos(pitch), -sin(pitch))
      func begin(_ position: MatScanPosition = .trail) {
        state.prepareHorizontal(.range, options: GameOptions(), scan: .example(position: position))
        state.beginTrailCapture()
      }
      func capture() -> CaptureInfo { state.trailCaptureInfo(info, up: up) }

      begin()
      XCTAssertNil(capture().groundScan)
      state.demo = false
      let measured = try XCTUnwrap(capture().groundScan)
      XCTAssertEqual(try XCTUnwrap(measured["scanHeightM"]), 0.9144, accuracy: 0.0001)
      let encoded = try JSONEncoder().encode(capture())
      XCTAssertEqual(try JSONDecoder().decode(CaptureInfo.self, from: encoded).groundScan, measured)
      XCTAssertNil(state.trailCaptureInfo(info, up: V3(0, 1, 0)).groundScan)
      state.beginTrailCapture()
      XCTAssertNil(capture().groundScan)
      begin()
      XCTAssertNotNil(capture().groundScan)
      state.leave()
      XCTAssertNil(capture().groundScan)
      begin()
      state.open(RoundRecord(.range, camera: .horizontal, golferID: state.golferID))
      XCTAssertNil(capture().groundScan)
      begin(.lead)
      XCTAssertNil(capture().groundScan)
    }

    func testImpactGroundScanSurvivesArchiveWithoutAffectingShots() throws {
      let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
      defer { try? FileManager.default.removeItem(at: root) }
      let room = RoundRecord(.shotLab, camera: .lead)
      var burst = fixture(room)
      let scan = MatScanSnapshot.example(position: .lead)
      let measured = try XCTUnwrap(scan.features(up: burst.sensorUp))
      burst.groundScan = measured
      let attempt = StrikeAttempt(burst)
      try burst.save(in: root.appendingPathComponent("Strike"), readings: attempt.readings)
      var shot = try attempt.sessionShot(in: room)
      shot.roundID = room.id
      shot.mapID = room.mapID
      let archived = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
      XCTAssertEqual(archived.capture.groundScan, measured)
      XCTAssertEqual(archived.calibration.height, 1.6, accuracy: 0.0001)
      XCTAssertNil(archived.launchForPlay)
      let link = try SavedImpact.linked(to: archived, root: root)
      XCTAssertEqual(try XCTUnwrap(link.metadata.groundScan?["scanHeightM"]), 0.9144, accuracy: 0.0001)
      burst.groundScan?["scanPosition"] = 1
      XCTAssertNil(try StrikeAttempt(burst).sessionShot(in: room).capture.groundScan)
    }
  #endif

  func testLeadRegistrationAcrossBagAndTeeRangeNeverInventsFlight() throws {
    let room = RoundRecord(.shotLab, camera: .lead)
    let sample = fixture(room)
    for club in ClubBag.groups.flatMap(\.clubs) {
      for gap in [0, 1, 35, 60, 70, 102] {
        var burst = sample
        burst.club = club
        burst.placement = .init(lensCM: 160, teeMM: gap, first: nil, second: nil)
        let shot = try StrikeAttempt(burst).sessionShot(in: room)
        let saved = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
        XCTAssertEqual(saved.impactClub, club)
        XCTAssertEqual(saved.calibration.tee, Double(gap) / 1000, accuracy: 1e-9)
        XCTAssertNil(saved.launchForPlay)
      }
    }
    var invalid = sample
    invalid.placement = .init(lensCM: 160, teeMM: 103, first: nil, second: nil)
    XCTAssertThrowsError(try StrikeAttempt(invalid).sessionShot(in: room))
  }

  func testMountAndLabResumeAcrossRoundTrip() throws {
    for map in [GameMap.range, .shotLab, .closest] + GameMap.courses {
      for mount in [GameCamera.lead, .closeTrail] {
        var item = RoundRecord(map, options: GameOptions(), camera: mount)
        item.impactClub = "Driver"
        let record = try JSONDecoder().decode(RoundRecord.self, from: JSONEncoder().encode(item))
        XCTAssertEqual(record.id, item.id)
        XCTAssertEqual(record.impactPilot(lastClub: "edited"), mount == .lead ? .strike : .closeDriver)
        XCTAssertEqual(record.impactPilot(lastClub: nil), mount == .lead ? .strike : .closeDriver)
        XCTAssertEqual(record.impactPilot(lastClub: "7 iron"), mount == .lead ? .strike : .closeIron)
      }
    }
  }

  func testNoReadSupportsLinkedReplayButNeverScoring() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    for close in [false, true] {
      let item = RoundRecord(.shotLab, camera: close ? .closeTrail : .lead)
      let burst = fixture(item, close: close)
      let attempt = StrikeAttempt(burst)
      let directory = root.appendingPathComponent(close ? "Horizontal Close" : "Strike")
      try burst.save(in: directory, readings: attempt.readings)
      var shot = try attempt.sessionShot(in: item)
      shot.roundID = item.id
      shot.mapID = item.mapID
      XCTAssertEqual(shot.id, burst.id)
      shot.reference.club = "Driver"
      XCTAssertEqual(shot.impactClub, "7 iron")
      XCTAssertEqual(shot.impactGameClub, "7 iron")
      XCTAssertTrue(SavedImpact.hasFrames(for: shot, root: root))
      XCTAssertEqual(shot.capture.fps, 240)
      XCTAssertNil(shot.launchForPlay)
      XCTAssertNil(shot.carry)
      XCTAssertFalse(SessionSummary.standalone(shot, in: item))
      let link = try SavedImpact.linked(to: shot, root: root)
      XCTAssertEqual(link.metadata.sessionID, item.id)
      XCTAssertEqual(try link.frames().count, 6 * 960 * 540)
      shot.roundID = UUID()
      XCTAssertThrowsError(try SavedImpact.linked(to: shot, root: root))
      try FileManager.default.removeItem(at: link.id.appendingPathComponent("frames.gray"))
      XCTAssertFalse(SavedImpact.hasFrames(for: shot, root: root))
    }
  }

  func testRejectsStaleAndIncompatibleBursts() {
    let room = RoundRecord(.range, camera: .lead)
    var burst = fixture(room)
    burst.club = nil
    XCTAssertEqual(try StrikeAttempt(burst).sessionShot(in: room).impactGameClub, "Recorded swing")
    XCTAssertThrowsError(try StrikeAttempt(burst).sessionShot(in: RoundRecord(.range, camera: .lead)))
    XCTAssertThrowsError(try StrikeAttempt(fixture(room, close: true)).sessionShot(in: room))
    burst.foam = PracticeBall()
    XCTAssertThrowsError(try StrikeAttempt(burst).sessionShot(in: room))
    var ended = room
    ended.ended = Date()
    XCTAssertThrowsError(try StrikeAttempt(fixture(room)).sessionShot(in: ended))
  }

  func testSavedMetricsRequireTheSameLaunchAndSpinAsTheFlight() throws {
    let room = RoundRecord(.shotLab, camera: .lead)
    var shot = try StrikeAttempt(fixture(room)).sessionShot(in: room)
    let launch = Launch(mph: 110, elevation: 18, direction: 1,
      impactSeconds: 0, medianPixelError: 0.2)
    let spin = SpinReading(source: .optical, rpm: 5100, axisDegrees: -3, reason: "Marker test")
    shot.analysis?.launch = launch
    shot.analysis?.spin = spin
    shot.analysis?.horizontalDelivery = HorizontalDelivery.fit(
      launch: launch, club: "7 iron", speed: 84, path: 2, attack: -4, face: 1,
      loft: 22, lateralMM: -3, heightMM: 2, source: "Test edge")
    XCTAssertNil(shot.launchForPlay)
    shot.rangeFlight = try XCTUnwrap(RegulationFlight.flight(
      .init(mph: 110, elevation: 18, direction: 1, rpm: 5100, axis: -3), optical: true))
    shot.mapID = room.mapID
    shot.roundID = room.id
    let stored = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
    XCTAssertTrue(SessionSummary.standalone(stored, in: room))
    XCTAssertEqual(stored.launchForPlay?.spin, 5100)
    let reading = try XCTUnwrap(ImpactReading.saved(stored))
    XCTAssertEqual(reading.speed, 84)
    XCTAssertEqual(reading.attack, -4)
    XCTAssertEqual(reading.edgeOffset, -3)
    XCTAssertNil(reading.strikeAcross)
    XCTAssertEqual(reading.relative ?? 0, -1, accuracy: 0.0001)
    XCTAssertEqual(reading.spinSource, "Optical spin")
    for source in [SpinReading.Source.estimated, .unavailable] {
      shot.analysis?.spin = SpinReading(source: source, rpm: 5100, axisDegrees: -3, reason: "Inconsistent source")
      XCTAssertNil(shot.launchForPlay)
    }
    shot.analysis?.spin = .none("No evidence")
    XCTAssertNil(shot.launchForPlay)
  }

  @MainActor func testLeadRoundKeepsTheGolfersSelectionBeforeTheFirstShot() throws {
    let owner = UUID()
    let original = UserDefaults.standard.string(forKey: GameCamera.preferenceKey)
    defer {
      UserDefaults.standard.set(original, forKey: GameCamera.preferenceKey)
      UserDefaults.standard.removeObject(forKey: ClubBag.key(for: owner))
      try? FileManager.default.removeItem(at: Store.library(for: owner))
    }
    let state = Session(golferID: owner)
    let monitor = StrikeMonitor(golferID: owner)
    let selected = ClubBag.current() == "7 wood" ? "SW 56°" : "7 wood"
    XCTAssertTrue(monitor.selectClub(selected))
    let room = try state.startImpact(.strike, map: .range, options: nil, resume: nil)
    try state.exitImpact(finish: false)
    let reopened = Session(golferID: owner)
    let resumed = try reopened.startImpact(.strike, map: .range, options: nil, resume: room)
    XCTAssertEqual(resumed.impactClub, selected)
  }

  @MainActor func testRetryCannotDuplicateShotAndResumeKeepsRules() async throws {
    let state = Session()
    var options = GameOptions()
    options.mulligans = false
    let original = UserDefaults.standard.string(forKey: GameCamera.preferenceKey)
    defer { UserDefaults.standard.set(original, forKey: GameCamera.preferenceKey) }
    let room = try state.startImpact(.closeIron, map: .range, options: options, resume: nil)
    XCTAssertEqual(GameCamera.preferred(), .horizontal)
    let attempt = StrikeAttempt(fixture(room, close: true))
    defer {
      try? FileManager.default.removeItem(at: RoundRecord.directory.appendingPathComponent(
        room.id.uuidString + ".json"))
      try? FileManager.default.removeItem(at: Store.root(for: room.golferID).appendingPathComponent(attempt.burst.id.uuidString))
    }
    let shot = try state.saveImpact(attempt, in: room)
    let retry = try state.saveImpact(attempt, in: room)
    XCTAssertEqual(shot.id, retry.id)
    XCTAssertEqual(state.currentShots.count, 1)
    try state.exitImpact(finish: false)
    XCTAssertNil(state.round)
    XCTAssertThrowsError(try state.saveImpact(attempt, in: room))
    XCTAssertThrowsError(try state.startImpact(.strike, map: .range, options: nil, resume: room))
    let resumed = try state.startImpact(.closeIron, map: .range, options: nil, resume: room)
    XCTAssertEqual(resumed.id, room.id)
    XCTAssertEqual(resumed.options?.mulligans, false)
    try state.exitImpact(finish: true)
    XCTAssertThrowsError(try state.startImpact(.closeIron, map: .range, options: nil, resume: room))
  }
}
