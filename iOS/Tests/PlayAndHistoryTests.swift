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

  func testPhonePositionsPreserveTheTwoExistingGameCameras() {
    XCTAssertEqual(PhonePosition(.swing), .behind)
    XCTAssertEqual(PhonePosition(.horizontal), .trail)
    XCTAssertEqual(PhonePosition.behind.camera, .swing)
    XCTAssertEqual(PhonePosition.trail.camera, .horizontal)
    XCTAssertNil(PhonePosition.lead.camera)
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
    let summary = SessionSummary(round, shots: [scored, discarded, pending, review, shot(in: RoundRecord(.range))],
                                 clips: [clip(scored.id, 1), unscored])
    XCTAssertEqual(summary.accepted.map(\.id), [scored.id])
    XCTAssertEqual(summary.recordings, Set([scored.id, unscored.id]))
    XCTAssertEqual(summary.unlinked.map(\.id), [unscored.id])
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
