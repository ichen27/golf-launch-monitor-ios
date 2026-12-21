import Foundation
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

  #if targetEnvironment(simulator)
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
