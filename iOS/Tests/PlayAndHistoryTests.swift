import SwiftUI
import XCTest

@testable import SwingScope

final class PlayAndHistoryTests: XCTestCase {
  private func shot(in round: RoundRecord, aim: Double = 0, first: [Double] = [125, 3],
                    end: [Double] = [132, -3]) -> Shot {
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    shot.roundID = round.id
    shot.game = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "7 iron",
      launch: GameLaunch(speed: 95, loft: 20, direction: 1, spin: 5800, axis: 0),
      aim: aim, wind: 0, bearing: 0, start: [0, 0], first: first, end: end,
      lie: "fairway", land: "fairway", penalty: false, putts: nil, picked: false,
      remaining: 3, carry: 125, total: 132, peak: 22, hang: 4, time: 5, trace: [])
    return shot
  }

  func testPhonePositionsRouteBothTrailMountsAndLead() {
    XCTAssertEqual(PhonePosition(.swing), .behind)
    XCTAssertEqual(PhonePosition(.horizontal), .trail)
    XCTAssertEqual(PhonePosition.behind.camera, .swing)
    XCTAssertEqual(PhonePosition.trail.camera, .horizontal)
    XCTAssertEqual(PhonePosition.lead.camera, .lead)
    XCTAssertEqual(PhonePosition(.closeTrail), .trail)
    XCTAssertEqual(PhonePosition(.lead), .lead)
    XCTAssertEqual(GameCamera.swing.label, "Behind · Full body")
    XCTAssertEqual(GameCamera.horizontal.label, "Trail-side close-up")
  }

  func testSavedCameraIsIndependentOfTheNextGameAndReadsOldSessions() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    XCTAssertEqual(GameCamera.preferred(in: defaults), .swing)
    defaults.set("strike", forKey: GameCamera.preferenceKey)
    XCTAssertEqual(GameCamera.preferred(in: defaults), .swing)
    for map in [GameMap.range, .closest, .shotLab] + GameMap.courses {
      for camera in GameCamera.allCases {
        camera.remember(in: defaults)
        XCTAssertEqual(GameCamera.preferred(in: defaults), camera)
        let record = RoundRecord(map, options: GameOptions(), camera: camera)
        let encoded = try JSONEncoder().encode(record)
        let other: GameCamera = camera == .swing ? .horizontal : .swing
        other.remember(in: defaults)
        let restored = try JSONDecoder().decode(RoundRecord.self, from: encoded)
        XCTAssertEqual(restored.cameraModel, camera)
        XCTAssertEqual(restored.camera, camera)
        XCTAssertEqual(restored.portrait, camera == .swing)
        XCTAssertEqual(restored.id, record.id)
        XCTAssertEqual(restored.options, record.options)
        XCTAssertTrue(SessionSummary(restored, shots: [], clips: []).detail.contains(camera.label))
        XCTAssertEqual(GameCamera.preferred(in: defaults), other)
      }
      var legacy = RoundRecord(map)
      XCTAssertNil(legacy.cameraModel)
      XCTAssertEqual(legacy.camera, .horizontal)
      legacy.portrait = true
      let data = try JSONEncoder().encode(legacy)
      XCTAssertEqual(try JSONDecoder().decode(RoundRecord.self, from: data).camera, .swing)
    }
  }

  @MainActor func testHorizontalPreflightDoesNotPublishUntilStarted() throws {
    let state = Session()
    let before = state.rounds.map(\.id)
    var options = GameOptions()
    options.targetYards = 75
    state.prepareHorizontal(.closest, options: options)
    let cancelled = try XCTUnwrap(state.round)
    state.closeGame(finish: false)
    XCTAssertEqual(state.rounds.map(\.id), before)
    XCTAssertFalse(RoundRecord.list().contains { $0.id == cancelled.id })
    state.prepareHorizontal(.closest, options: options)
    let item = try XCTUnwrap(state.round)
    defer {
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(item.id.uuidString + ".json"))
    }
    XCTAssertTrue(state.startHorizontal())
    XCTAssertTrue(state.startHorizontal())
    XCTAssertEqual(state.rounds.filter { $0.id == item.id }.count, 1)
    let saved = try XCTUnwrap(RoundRecord.list().first { $0.id == item.id })
    XCTAssertEqual(saved.cameraModel, .horizontal)
    XCTAssertEqual(saved.options?.targetYards, 75)
    state.closeGame(finish: false)
    state.open(saved)
    XCTAssertEqual(state.round?.id, item.id)
    XCTAssertEqual(state.round?.camera, .horizontal)
    state.open(RoundRecord(.range, camera: .swing))
    XCTAssertFalse(state.startHorizontal())
  }

  func testStandaloneCarryAndUnacknowledgedGameCaptureStayDistinct() {
    let standalone = RoundRecord(.range, camera: .horizontal)
    var recorded = shot(in: standalone)
    recorded.game = nil
    recorded.rangeFlight = RegulationProjection(
      launch: .init(mph: 90, elevation: 20, direction: 0, rpm: 4500, axis: 0),
      usedOpticalSpin: false, carryYards: 120, sideYards: 0, peakFeet: 50, seconds: 5,
      landingAngle: 42, points: [], stepSeconds: 0.1, modelVersion: 0)
    XCTAssertTrue(SessionSummary.standalone(recorded, in: standalone))
    let game = RoundRecord(.range, options: GameOptions(), camera: .horizontal)
    XCTAssertFalse(SessionSummary.standalone(recorded, in: game))
    var older = RoundRecord(.range)
    recorded.roundID = older.id
    recorded.sourceSignal = .motion
    XCTAssertTrue(SessionSummary(older, shots: [recorded], clips: []).accepted.isEmpty)
    older.portrait = true
    XCTAssertEqual(SessionSummary(older, shots: [recorded], clips: []).cameraLabel, "Trail side + Behind")
    XCTAssertEqual(older.camera, .swing)
  }

  func testLabCountsOnlyMatchingReadsAndNeverRequiresAStroke() throws {
    let round = RoundRecord(.shotLab, options: GameOptions(), camera: .swing)
    XCTAssertEqual(round.map?.mode, .shotLab)
    XCTAssertEqual(PortraitMode(map: round.map).map?.id, round.mapID)
    XCTAssertFalse(GameMode.shotLab.acceptsTarget(nil))
    var read = shot(in: round)
    read.game = nil
    read.mapID = round.mapID
    read.portraitClipID = read.id
    read.rangeFlight = RegulationProjection(
      launch: .init(mph: 91, elevation: 15, direction: 3, rpm: 4500, axis: 0),
      usedOpticalSpin: false, carryYards: 120, sideYards: 6, peakFeet: 50, seconds: 5,
      landingAngle: 42, points: [], stepSeconds: 0.1, modelVersion: 0)
    XCTAssertNil(SavedPlay(read))
    XCTAssertTrue(SessionSummary.standalone(read, in: round))
    var error = read
    error.error = "Invalid launch"
    var review = read
    review.sourceSignal = .overflow
    var noLaunch = read
    noLaunch.rangeFlight = nil
    var wrongMap = read
    wrongMap.mapID = GameMap.range.id
    let summary = SessionSummary(round, shots: [read, error, review, noLaunch, wrongMap, shot(in: round)], clips: [])
    XCTAssertEqual(summary.accepted.map(\.id), [read.id])
    XCTAssertEqual(summary.accepted.first?.carry, 120)
    XCTAssertNil(summary.session.checkpoint)
  }

  func testLabRetainsLaunchOnlyReadWithoutCountingCarry() throws {
    for camera in [GameCamera.horizontal, .lead, .closeTrail] {
      let round = RoundRecord(.shotLab, options: GameOptions(), camera: camera)
      var partial = shot(in: round)
      partial.game = nil
      partial.mapID = round.mapID
      partial.impactCamera = camera.usesBurst ? camera : nil
      let launch = Launch(mph: 112, elevation: 15, direction: 2, impactSeconds: 0.1, medianPixelError: 0.3)
      partial.analysis = Analysis(times: [], track: [], launch: launch, status: "Launch saved")
      let displayed = try XCTUnwrap(partial.labReading(in: round))
      XCTAssertEqual(ImpactReading.review(displayed)?.ball, 112)
      XCTAssertNil(displayed.carry)
      XCTAssertFalse(SessionSummary.standalone(partial, in: round))
      XCTAssertNil(partial.labReading(in: RoundRecord(.shotLab, camera: camera)))

      var rejected = partial
      rejected.sourceSignal = .overflow
      XCTAssertNil(rejected.labReading(in: round))
      rejected = partial
      rejected.error = "Could not save"
      XCTAssertNil(rejected.labReading(in: round))
      rejected = partial
      rejected.analysis?.launch = nil
      XCTAssertNil(rejected.labReading(in: round))
      rejected = partial
      rejected.analysis?.launch = Launch(mph: .nan, elevation: 15, direction: 2,
        impactSeconds: 0.1, medianPixelError: 0.3)
      XCTAssertNil(rejected.labReading(in: round))
    }
  }

  func testPlayAllowsOnlyLeadAndSkipsOlderMountsWithoutChangingTheirSavedIdentity() {
    XCTAssertEqual(PlayCamera.initial, .lead)
    XCTAssertEqual(GameCamera.allCases.filter(PlayCamera.allows), [.lead])
    for map in [GameMap.range, .closest, .shotLab] + GameMap.courses {
      let otherMounts = [GameCamera.swing, .closeTrail, .horizontal].map { RoundRecord(map, camera: $0) }
      var finished = RoundRecord(map, camera: .lead)
      finished.ended = Date()
      var preview = RoundRecord(map, camera: .lead)
      preview.previewSession = true
      let archived = otherMounts + [RoundRecord(map), finished, preview]
      XCTAssertNil(archived.firstPlayable)
      let lead = RoundRecord(map, camera: .lead)
      XCTAssertEqual((archived + [lead]).firstPlayable?.id, lead.id)
      XCTAssertEqual(otherMounts.map(\.camera), [.swing, .closeTrail, .horizontal])
    }
  }

  func testResumeSkipsFinishedAndUnavailableRounds() throws {
    let prior = RoundRecord(.range)
    var finished = RoundRecord(.closest)
    finished.ended = Date()
    let missing = RoundRecord(GameMap(id: "old", name: "Old course", mode: .course,
                                      holes: 18, renderer: .practice))
    XCTAssertEqual([finished, missing, prior].firstResumable?.id, prior.id)
    XCTAssertNil([finished, missing].firstResumable)
  }

  func testOptionsAreValidatedAndSeparateForEachMode() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    var pin = GameOptions()
    pin.targetYards = 75
    pin.remember(for: .closest, defaults: defaults)
    pin.targetYards = 81
    pin.remember(for: .closest, defaults: defaults)
    XCTAssertEqual(GameOptions.saved(for: .closest, defaults: defaults).targetYards, 75)
    XCTAssertEqual(GameOptions.saved(for: .range, defaults: defaults), GameOptions())
    XCTAssertEqual(GameOptions.saved(for: GameMap.courses[0], defaults: defaults), GameOptions())
  }

  func testUnscoredAndDuplicateMediaStaySeparate() {
    var round = RoundRecord(.range)
    round.portrait = true
    var scored = shot(in: round)
    scored.portraitClipID = scored.id
    var discarded = shot(in: round)
    discarded.game?.mulligan = true
    let pending = shot(in: round)
    round.checkpoint = GameCheckpoint(number: 1, strokes: 1, scores: [], pos: [0,0],
      aim: 0, wind: 0, bearing: 0, pending: pending.id)
    var review = shot(in: round)
    review.game = nil
    func clip(_ id: UUID, _ number: Int) -> FullSwingClip {
      FullSwingClip(id: id, requestedAt: Date(), club: "7 iron", mount: .portrait,
        capture: FlightMovie.format, viewpoint: .trailArm, lensCM: 90, teeMM: 0,
        alignment: nil, focalPixels: 500, upRaw: [-1,0,0], configuredReadoutSeconds: nil,
        automatic: .init(session: round.id, sequence: number, detectedAt: Date()))
    }
    let unscored = clip(UUID(), 2)
    var kept = clip(UUID(), 3)
    kept.automatic = .init(session: round.id, sequence: 3, detectedAt: nil, reviewOnly: true)
    var obscured = clip(UUID(), 4)
    obscured.automatic?.reviewOnly = true
    XCTAssertFalse(obscured.manuallyKept)
    let summary = SessionSummary(round, shots: [scored, discarded, pending, review, shot(in: RoundRecord(.range))],
                                 clips: [clip(scored.id, 1), unscored, kept, obscured])
    XCTAssertEqual(summary.accepted.map(\.id), [scored.id])
    XCTAssertEqual(summary.recordings, Set([scored.id, unscored.id, kept.id, obscured.id]))
    XCTAssertEqual(summary.unlinked.map(\.id), [unscored.id, kept.id, obscured.id])
    XCTAssertEqual(summary.unlinkedAttempts, 1)
  }

  private func impact(close: Bool = false, foam: Bool = false) -> StrikeCapture {
    let frames = [11, 17].enumerated().map {
      StrikeCapture.Frame(time: 5 + Double($0.offset) / 240,
                          pixels: Data(repeating: UInt8($0.element), count: 960 * 540))
    }
    return StrikeCapture(
      frames: frames, samples: [.init(x: 320, y: 270, diameter: 18, time: 5)],
      width: 960, height: 540, fov: 66, tilt: 58, roll: 0, direction: 1,
      close: close, closeDriver: close, foam: foam ? PracticeBall(grams: 7) : nil)
  }

  func testSavedImpactsOpenBothPositionsIncludingLegacyAndNoReads() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    XCTAssertEqual(SavedImpact.list(in: root).unreadable, 0)
    let lead = root.appendingPathComponent("Strike")
    try impact().save(in: lead)
    let session = UUID()
    var foam = impact(foam: true)
    foam.sessionID = session
    foam.club = "PW"
    try foam.save(in: lead)
    var shot = impact()
    shot.sessionID = session
    try shot.save(in: lead, readings: ["ballMPH": 91.2])
    let club = [["time": 5.0, "x": 295, "y": 270, "width": 40]]
    try impact(close: true).save(in: root.appendingPathComponent("Horizontal Close"),
                                 readings: ["ballMPH": 114.3, "clubPoints": club])
    let listing = SavedImpact.list(in: root)
    XCTAssertEqual(listing.unreadable, 0)
    XCTAssertEqual(listing.items.count, 4)
    let groups = SavedImpactSession.grouped(listing.items)
    XCTAssertEqual(groups.count, 2)
    let recent = try XCTUnwrap(groups.first { $0.id == session })
    XCTAssertEqual(recent.items.count, 2)
    XCTAssertTrue(recent.summary.contains("1/1 launch reads · 1 foam"))
    XCTAssertTrue(recent.items.contains { $0.metadata.club == "PW" })
    let trail = try XCTUnwrap(listing.items.first { $0.camera == "Trail side" })
    XCTAssertEqual(trail.metadata.club, "Driver")
    XCTAssertEqual(trail.metadata.estimates.ballMPH, 114.3)
    XCTAssertEqual(trail.metadata.estimates.clubPoints?.first?.x, 295)
    let regulation = try XCTUnwrap(listing.items.first {
      $0.camera == "Lead side" && $0.metadata.sessionID == nil
    })
    XCTAssertEqual(regulation.reading, "No read")
    XCTAssertEqual(regulation.departure, 1)
    XCTAssertEqual(listing.items.first { $0.metadata.practiceBall != nil }?.reading, "Replay only")
    let data = try regulation.frames()
    XCTAssertEqual(data.count, 2 * 960 * 540)
    XCTAssertEqual(data[960 * 540], 17)
    XCTAssertEqual(regulation.image(data, at: 1)?.width, 960)
    XCTAssertNil(regulation.image(data, at: 2))
  }

  @MainActor
  func testImpactTracersFollowFrameTimesAndDoNotBridgeDroppedFrames() throws {
    for rate in [120.0, 240.0] {
      let times = [0, 1, 2, 4, 5].map { 100.0 + Double($0) / rate }
      let flat = Data(repeating: 48, count: 960 * 540)
      let frames = times.map { StrikeCapture.Frame(time: $0, pixels: flat) }
      let samples = times.indices.dropFirst().map {
        StrikeSample(x: 680 - Double($0) * 60, y: 240, diameter: 18, time: times[$0])
      }
      let burst = StrikeCapture(frames: frames, samples: samples, width: 960, height: 540,
                                fov: 62, tilt: 58, roll: 0, direction: -1, foam: PracticeBall(grams: 7))
      let attempt = StrikeAttempt(burst)
      let track = ImpactTrace(attempt)
      XCTAssertTrue(track.joins(track.ball[0], track.ball[1]))
      XCTAssertFalse(track.joins(track.ball[1], track.ball[2]))
      XCTAssertTrue(track.joins(track.ball[2], track.ball[3]))
      XCTAssertFalse(track.joins(track.ball[0], track.ball[2]))
      XCTAssertEqual(track.visible(track.ball, at: 2).map(\.x), [620, 560])
      XCTAssertTrue(track.visible(track.ball, at: -1).isEmpty)
      XCTAssertTrue(track.visible(track.ball, at: 5).isEmpty)
      func render(_ i: Int) throws -> Data {
        let view = ImpactTracer(attempt: attempt, index: i)
          .frame(width: 480, height: 270).background(Color.black)
        return try XCTUnwrap(ImageRenderer(content: view).uiImage?.pngData())
      }
      let first = try render(1)
      XCTAssertNotEqual(first, try render(0))
      XCTAssertNotEqual(first, try render(2))
      XCTAssertEqual(first, try render(1))
    }
  }

  func testSavedImpactsKeepGoodMetadataAndRejectInvalidFramesAndClocks() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let lead = root.appendingPathComponent("Strike")
    try impact().save(in: lead)
    let item = try XCTUnwrap(SavedImpact.list(in: root).items.first)
    let frames = item.id.appendingPathComponent("frames.gray")
    try Data([10]).write(to: frames)
    XCTAssertEqual(SavedImpact.list(in: root).items.count, 1)
    XCTAssertThrowsError(try item.frames())
    let json = item.id.appendingPathComponent("capture.json")
    var metadata = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: json)) as? [String: Any])
    metadata["timesSeconds"] = [5.0, 5.0]
    try JSONSerialization.data(withJSONObject: metadata).write(to: json)
    try impact(foam: true).save(in: lead)
    let listing = SavedImpact.list(in: root)
    XCTAssertEqual(listing.items.count, 1)
    XCTAssertEqual(listing.unreadable, 1)
    XCTAssertEqual(listing.items.first?.metadata.practiceBall?.grams, 7)
    XCTAssertTrue(FileManager.default.fileExists(atPath: frames.path))
  }

  func testDispersionUsesEndpointAndAimWithOneScale() throws {
    let round = RoundRecord(.range)
    let a = shot(in: round, aim: .pi / 2, first: [0, 100], end: [-10, 110])
    let carry = try XCTUnwrap(RangeMark(a, endpoint: .carry))
    let total = try XCTUnwrap(RangeMark(a, endpoint: .total))
    XCTAssertEqual(carry.side, 0, accuracy: 0.001)
    XCTAssertEqual(total.side, 10 / 0.9144, accuracy: 0.001)
    let map = RangeProjection(marks: [carry, total], size: CGSize(width: 320, height: 260))
    let p = map.point(carry), q = map.point(total)
    XCTAssertEqual(q.x - p.x, p.y - q.y, accuracy: 0.001)
    XCTAssertNil(RangeMark(shot(in: round, first: []), endpoint: .carry))
    XCTAssertNil(RangeMark.median([]))
    XCTAssertEqual(RangeMark.median([90, 150, 145, 170]), 147.5)
  }

  func testAllBundledHolePreviewsMatchPlayableLayout() throws {
    let course = try XCTUnwrap(HoleLayout.pebble)
    XCTAssertEqual(course.paths.count, 18)
    XCTAssertFalse(course.layers["green"]?.isEmpty ?? true)
    for hole in 1...18 {
      let route = course.route(hole)
      let map = try XCTUnwrap(HoleProjection(route: route, size: CGSize(width: 320, height: 460)))
      let tee = map(try XCTUnwrap(route.first)), pin = map(try XCTUnwrap(route.last))
      XCTAssertEqual(pin.x, tee.x, accuracy: 0.001)
      XCTAssertLessThan(pin.y, tee.y)
      for point in route {
        XCTAssertTrue(CGRect(x: 0, y: 0, width: 320, height: 460).contains(map(point)))
      }
    }
    XCTAssertTrue(course.route(19).isEmpty)
  }
}
