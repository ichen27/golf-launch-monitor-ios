import AVFoundation
import WebKit
import XCTest
import simd

@testable import SwingScope

final class GameTests: XCTestCase {
  @MainActor func testUnityStartupFailureDoesNotLoadGameplay() async throws {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 844, height: 390))
    let page = WKWebView()
    let file = try XCTUnwrap(Bundle.main.url(forResource: "range", withExtension: "html"))
    let failed = expectation(description: "Report missing Unity player")
    let surface = GolfSurface(page: page, file: file, startPlayer: { _ in nil }) {
      failed.fulfill()
    }
    surface.frame = window.bounds
    window.addSubview(surface)
    defer {
      surface.stop()
      surface.removeFromSuperview()
    }
    await fulfillment(of: [failed], timeout: 5)
    XCTAssertNil(page.url)
    XCTAssertFalse(page.isLoading)
    XCTAssertNil(page.backForwardList.currentItem)
  }


  func testResumeAndFinishAreDurable() throws {
    let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: tmp) }
    var a = RoundRecord(.range)
    try a.save(in: tmp)
    var b = RoundRecord(GameMap.courses[0])
    b.checkpoint = GameCheckpoint(
      number: 7, strokes: 2, scores: [5] + Array(repeating: nil, count: 17), pos: [1, 2], aim: 0.3,
      wind: 5, bearing: 0, pending: nil)
    try b.save(in: tmp)
    a.ended = Date()
    try a.save(in: tmp)
    let items = RoundRecord.list(in: tmp)
    XCTAssertEqual(items.count, 2)
    XCTAssertNotNil(items.first(where: { $0.id == a.id })?.ended)
    let resumed = try XCTUnwrap(items.first(where: { $0.id == b.id })?.checkpoint)
    XCTAssertEqual(resumed.scores.first, 5)
    XCTAssertEqual(resumed.number, 7)
    XCTAssertEqual(resumed.pos, [1, 2])
    XCTAssertNoThrow(try resumed.validate(for: GameMap.courses[0]))
    XCTAssertThrowsError(try resumed.validate(for: .range))
  }

  func testSeparatePinScoringAndResume() throws {
    var record = RoundRecord(.closest)
    let checkpoint = GameCheckpoint(
      number: 1, strokes: 150, scores: [], pos: [0, 0],
      aim: 1, wind: 0, bearing: 0, pending: nil, target: 150, offset: 2)
    record.checkpoint = checkpoint
    let stored = try JSONDecoder().decode(RoundRecord.self, from: JSONEncoder().encode(record))
    XCTAssertEqual(stored.map?.mode, .closest)
    XCTAssertEqual(stored.checkpoint?.target, 150)
    XCTAssertNoThrow(try checkpoint.validate(for: .closest))
    XCTAssertThrowsError(try checkpoint.validate(for: .range))
    func attempt(_ pin: Double, _ remaining: Double, _ hit: Bool) -> GameStroke {
      GameStroke(
        id: UUID(), source: .preset, hole: 1, stroke: 151, club: "Iron",
        launch: GameLaunch(speed: 90, loft: 18, direction: 0, spin: 5000, axis: 0), aim: 0, wind: 0,
        bearing: 0, start: [0, 0], first: [125, 0], end: [128, 0], lie: "fairway", land: "fairway",
        penalty: false, putts: nil, picked: false, remaining: remaining, carry: 125, total: 128,
        peak: 20, hang: 3, time: 4, trace: [[0, 0, 0, 0], [4, 128, 0, 0]], target: pin, onGreen: hit
      )
    }
    let winner = attempt(150, 0.7, true)
    let best = GameStroke.closestByTarget([
      attempt(150, 2, true), winner, attempt(150, 0.7, true),
      attempt(150, 0.2, false), attempt(175, 0, true), attempt(250, 40, false),
    ])
    XCTAssertEqual(best.count, 2)
    XCTAssertEqual(best[150]?.id, winner.id)
    XCTAssertEqual(best[175]?.pinDistance, "0.0 ft")
    XCTAssertNoThrow(try winner.validate(for: .closest))
    XCTAssertThrowsError(try winner.validate(for: .range))
    XCTAssertThrowsError(try attempt(0, 2, true).validate(for: .closest))
  }

  func testSavedReplayRestoresLegacyMapsWithoutMovie() throws {
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    XCTAssertNil(SavedPlay(shot))
    let path = [[0.0, 0, 0, 0], [1, 25, 4, 7], [2, 33, 8, 0], [3, 40, 9, 0]]
    shot.game = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "Wedge",
      launch: GameLaunch(speed: 60, loft: 32, direction: 1, spin: 4800, axis: 4), aim: 0.2, wind: 0,
      bearing: 0, start: [0, 0],
      first: [33, 8], end: [40, 9], lie: "fairway", land: "fairway", penalty: false, putts: nil,
      picked: false,
      remaining: 8, carry: 34, total: 41, peak: 7, hang: 2, time: 3, trace: path)
    XCTAssertFalse(shot.hasMovie)
    XCTAssertEqual(SavedPlay(shot)?.map.id, "pebble")
    shot.game?.target = 0
    XCTAssertEqual(SavedPlay(shot)?.map.id, "range")
    shot.game?.target = 150
    shot.game?.onGreen = false
    XCTAssertEqual(SavedPlay(shot)?.map.id, "cove-pins")
    shot.mapID = "unknown-course"
    XCTAssertNil(SavedPlay(shot))
    shot.mapID = "pebble"
    XCTAssertNil(SavedPlay(shot))
    shot.mapID = nil
    shot.id = UUID()
    XCTAssertNil(SavedPlay(shot))
  }

  @MainActor func testMapMarksUseClubAndScoredPositionOnResume() throws {
    let state = Session()
    for map in [GameMap.range, .closest, GameMap.courses[0]] {
      var room = RoundRecord(map)
      var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
      shot.roundID = room.id
      let pin: Double? = map.mode == .closest ? 150 : map.mode == .range ? 0 : nil
      shot.game = GameStroke(
        id: shot.id, source: .capture, hole: 1, stroke: 1, club: "SW 56°",
        launch: GameLaunch(speed: 60, loft: 32, direction: 1, spin: 4800, axis: 4), aim: 0,
        wind: 0, bearing: 0, start: [0, 0], first: [33, 8], end: [40, 9], lie: "fairway",
        land: "fairway", penalty: false, putts: nil, picked: false, remaining: 8, carry: 34,
        total: 41, peak: 7, hang: 2, time: 3, trace: [], target: pin)
      room.checkpoint = GameCheckpoint(
        number: 1, strokes: 1, scores: [], pos: [0, 0], aim: 0, wind: 0, bearing: 0,
        pending: nil, target: pin)
      func marks() throws -> [[String: Any]] {
        let data = Data(try state.initialGameData(room).utf8)
        let json = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        return try XCTUnwrap(json?["marks"] as? [[String: Any]])
      }
      state.saved = [shot]
      let previous = try marks()
      XCTAssertEqual(previous.count, 1)
      XCTAssertEqual(previous.first?["club"] as? String, "SW 56°")
      XCTAssertEqual(previous.first?["end"] as? [Double], map.mode == .closest ? [33, 8] : [40, 9])
      room.checkpoint?.pending = shot.id
      XCTAssertTrue(try marks().isEmpty)
      room.checkpoint?.pending = nil
      state.saved[0].game?.mulligan = true
      XCTAssertTrue(try marks().isEmpty)
    }
  }

  func testLargeBucketOfBalls() throws {
    let bucket = GameCheckpoint(
      number: 1, strokes: 150, scores: [], pos: [0, 0],
      aim: 0, wind: 0, bearing: 0, pending: nil)
    XCTAssertNoThrow(try bucket.validate(for: .range))
  }

  func testFinishingPendingHoleKeepsAutomaticPutts() {
    let stroke = GameStroke(
      id: UUID(), source: .preset, hole: 18, stroke: 3, club: "Wedge",
      launch: GameLaunch(speed: 50, loft: 32, direction: 0, spin: 5700, axis: 0), aim: 0, wind: 0,
      bearing: 0, start: [0, 0], first: [50, 0], end: [53, 0], lie: "green", land: "green",
      penalty: false, putts: 2, picked: false, remaining: 7, carry: 50, total: 53, peak: 12,
      hang: 3, time: 4, trace: [[0, 0, 0, 0], [4, 53, 0, 0]])
    var checkpoint = GameCheckpoint(
      number: 18, strokes: 2,
      scores: Array(repeating: nil, count: 18), pos: [0, 0], aim: 0, wind: 0, bearing: 0,
      pending: stroke.id)
    checkpoint.finish(with: stroke)
    XCTAssertEqual(checkpoint.scores[17], 5)
    XCTAssertNil(checkpoint.pending)
  }

  func testShotWithoutSessionStillOpens() throws {
    let s = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    let old = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(s))
    XCTAssertNil(old.game)
    XCTAssertNil(old.roundID)
    XCTAssertNil(old.launchForPlay)
    XCTAssertEqual(s.movie.deletingLastPathComponent(), s.metadata.deletingLastPathComponent())
  }

  @MainActor func testPreviewCannotResumeOrReplaceLiveRound() throws {
    let session = Session()
    session.prepareHorizontal(.range, options: GameOptions())
    XCTAssertTrue(session.startHorizontal(preview: false))
    let original = try XCTUnwrap(session.round)
    XCTAssertTrue(session.startHorizontal(preview: true))
    let preview = try XCTUnwrap(session.round)
    defer {
      for id in [original.id, preview.id] {
        try? FileManager.default.removeItem(
          at: RoundRecord.directory.appendingPathComponent(id.uuidString + ".json"))
      }
    }
    XCTAssertNotEqual(preview.id, original.id)
    XCTAssertEqual(preview.previewSession, true)
    XCTAssertEqual([preview, original].firstResumable?.id, original.id)
    session.open(original)
    XCTAssertTrue(session.startHorizontal(preview: false))
    XCTAssertEqual(session.round?.id, original.id)
    XCTAssertEqual(session.round?.previewSession, false)
  }

  @MainActor func testOriginalVideoSurvivesRoundAndMulligan() async throws {
    let state = Session()
    state.begin(GameMap.courses[0])
    let room = try XCTUnwrap(state.round)
    var shot = Shot(
      calibration: try Assets.replay(), capture: FlightMovie.format, reference: Reference())
    defer {
      try? FileManager.default.removeItem(at: shot.folder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(room.id.uuidString + ".json"))
    }
    try state.link(&shot)
    let launch = Launch(
      mph: 80, elevation: 20, direction: 2, impactSeconds: 0.1, medianPixelError: 0.6)
    shot.analysis = Analysis(
      times: [0.1], track: [], launch: launch, status: "Test",
      spin: SpinReading(source: .optical, rpm: 3500, axisDegrees: 1, reason: "Test"))
    try shot.save()
    let movie = try Data(contentsOf: Assets.file("Replay.mov"))
    try movie.write(to: shot.movie)
    state.replace(shot)
    let stroke = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "Iron",
      launch: try XCTUnwrap(shot.launchForPlay), aim: 0, wind: 0, bearing: 0, start: [0, 0],
      first: [80, 0], end: [85, 0], lie: "rough", land: "rough", penalty: false, putts: nil,
      picked: false, remaining: 150, carry: 80, total: 85, peak: 20, hang: 3, time: 4,
      trace: [[0, 0, 0, 0], [2, 40, 0, 20], [4, 85, 0, 0]])
    func checkpoint(_ pending: UUID?) -> GameCheckpoint {
      GameCheckpoint(
        number: 1, strokes: 0, scores: Array(repeating: nil, count: 18), pos: [0, 0], aim: 0,
        wind: 0, bearing: 0, pending: pending)
    }
    var proposed = room
    proposed.checkpoint = checkpoint(shot.id)
    XCTAssertThrowsError(try state.commitGame(stroke, for: shot, in: proposed) { _ in
      throw CocoaError(.fileWriteOutOfSpace)
    })
    XCTAssertNil(state.currentShots.first?.game)
    XCTAssertNil(Store.list().first { $0.id == shot.id }?.game)
    XCTAssertNil(RoundRecord.list().first { $0.id == room.id }?.checkpoint)
    XCTAssertEqual(try Data(contentsOf: shot.movie), movie)
    try await state.accept(
      GameEvent(action: .shot, state: checkpoint(shot.id), shot: stroke), in: room.id)
    XCTAssertTrue(try state.initialGameData(XCTUnwrap(state.round)).contains(shot.id.uuidString))
    try await state.accept(
      GameEvent(action: .mulligan, state: checkpoint(nil), shot: nil), in: room.id)
    do {
      try await state.accept(
        GameEvent(action: .shot, state: checkpoint(shot.id), shot: stroke), in: room.id)
      XCTFail("Stale shot rolled back the mulligan")
    } catch {}
    XCTAssertNil(state.round?.checkpoint?.pending)
    let saved = Store.list().filter { $0.roundID == room.id }
    XCTAssertEqual(saved.count, 1)
    XCTAssertTrue(saved[0].game?.mulligan == true)
    XCTAssertEqual(saved[0].analysis?.spin?.rpm, 3500)
    XCTAssertEqual(try Data(contentsOf: saved[0].movie), movie)
    XCTAssertEqual(saved[0].game?.total, 85)
    XCTAssertEqual(saved[0].mapID, room.mapID)
    let replay = try XCTUnwrap(SavedPlay(saved[0]))
    XCTAssertEqual(replay.map.id, room.mapID)
    XCTAssertEqual(replay.stroke.trace, stroke.trace)
    XCTAssertEqual(replay.stroke.start, stroke.start)
    XCTAssertEqual(replay.stroke.hang, stroke.hang)
    XCTAssertEqual(replay.stroke.aim, stroke.aim)
    XCTAssertFalse(replay.script.contains("swingScopeSession"))
    state.closeGame(finish: true)
    XCTAssertNil(state.round)
    do {
      try await state.accept(
        GameEvent(action: .checkpoint, state: checkpoint(nil), shot: nil), in: room.id)
      XCTFail("Closed session accepted an event")
    } catch {}
  }

  func testFlightVideoPlayable() async throws {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent(
      UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: file) }
    let stroke = GameStroke(
      id: UUID(), source: .preset, hole: 1, stroke: 151, club: "Iron",
      launch: GameLaunch(speed: 100, loft: 18, direction: 0, spin: 4000, axis: 4), aim: 0, wind: 0,
      bearing: 0, start: [0, 0], first: [120, 0], end: [125, 0], lie: "fairway", land: "fairway",
      penalty: false, putts: nil, picked: false, remaining: 100, carry: 120, total: 125, peak: 20,
      hang: 3, time: 4,
      trace: [[0, 0, 0, 0], [1, 40, 0, 16], [2, 80, 0, 20], [3, 120, 0, 0], [4, 125, 0, 0]])
    try stroke.validate(for: .range)
    try await FlightMovie.write(stroke, to: file)
    let asset = AVURLAsset(url: file)
    let duration = try await asset.load(.duration)
    XCTAssertEqual(duration.seconds, 4, accuracy: 0.06)
    let tracks = try await asset.loadTracks(withMediaType: .video)
    XCTAssertEqual(tracks.count, 1)
  }
}

extension GameTests {
  private func trailStereoFixture() -> (Session, StereoTrial, CaptureInfo) {
    let state = Session(golferID: UUID())
    state.prepareHorizontal(.range, options: GameOptions())
    state.beginTrailCapture()
    state.demo = false
    state.useTrailManualHeight(1.05)
    state.calibration.up = V3(0, 0.8, -0.6)
    state.calibration.focal = 660
    let info = CaptureInfo(fps: 240, width: 1920, height: 1080,
      exposure: 0.001, iso: 100, camera: "Test", demo: false)
    state.format = info
    let frame = StereoFrame(width: 1920, height: 1080, luma: [], fx: 1368, fy: 1368,
      cx: 960, cy: 540, pts: 0)
    let pair = StereoPair(main: frame, ultra: frame, rotation: matrix_identity_double3x3,
      translation: SIMD3(0.017, 0, 0), up: V3(0, -0.8, -0.6))
    var trial = StereoTrial()
    trial.pairs = Array(repeating: .init(pair), count: 3)
    trial.floor = StereoFloorResult(heightMeters: 0.932, accepted: true, reason: "Test")
    trial.highSpeed = .init(frame)
    trial.measuredIntrinsics = true
    trial.configuredFPS = 240
    var cadence = StereoCadence()
    for frame in 0...144 { cadence.append(Double(frame) / 240) }
    trial.cadence = cadence
    trial.checkGravity(pair.up)
    trial.stillness = StereoHandoffResult(accepted: true)
    trial.handoff = StereoHandoffResult(accepted: true)
    return (state, trial, info)
  }

  func testTrailStereoAppliesScaleWithoutSettingAimAndFreezesBeforeAnalysis() throws {
    let (state, trial, info) = trailStereoFixture()
    state.applyTrailStereo(trial)
    XCTAssertEqual(state.calibration.height, 0.932)
    XCTAssertEqual(state.calibration.focal, 684)
    XCTAssertNil(state.calibration.matStart)
    let up = state.calibration.up
    let uncertain = state.trailCaptureInfo(info, up: up)
    XCTAssertEqual(uncertain.stereo?.trial.id, trial.id)
    XCTAssertNil(uncertain.stereo?.address)
    var placement = state.calibration
    placement.ball = Pixel(479.5, 269.5)
    placement.matStart = Pixel(479.5, 350)
    placement.target = Pixel(479.5, 150)
    let capture = state.trailCaptureInfo(info, up: up, placement: placement)
    let shot = Shot(calibration: placement, capture: capture, reference: Reference())
    let archived = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
    XCTAssertNil(archived.analysis)
    XCTAssertEqual(archived.capture.stereo?.address?.pixel960, placement.ball)
    XCTAssertNotNil(archived.capture.stereo?.address?.forward)
    XCTAssertEqual(archived.capture.stereo?.manualHeightMeters, 1.05)
    state.observeTrailStereo(up: V3(0, 1, 0), info: info)
    state.observeTrailStereo(up: up, info: info)
    XCTAssertTrue(state.trailStereoBlocking)
    XCTAssertNil(state.trailCaptureInfo(info, up: up).stereo?.heightMeters)
    XCTAssertEqual(state.calibration.height, 1.05)
    XCTAssertEqual(state.calibration.focal, 660)
    XCTAssertEqual(archived.capture.stereo?.heightMeters, 0.932)
  }

  func testTrailStereoFailureManualOverrideRestartAndScanIsolation() throws {
    let (state, trial, info) = trailStereoFixture()
    let up = state.calibration.up
    var failed = trial
    failed.floor = StereoFloorResult(reason: "Weak surface")
    state.applyTrailStereo(failed)
    XCTAssertTrue(state.trailStereoBlocking)
    state.useTrailManualHeight(1.1)
    XCTAssertFalse(state.trailStereoBlocking)
    XCTAssertEqual(state.trailCaptureInfo(info, up: up).stereo?.trial.floor?.reason, "Weak surface")
    state.retryTrailStereo()
    state.applyTrailStereo(trial)
    state.useTrailManualHeight(1.15)
    XCTAssertEqual(state.calibration.height, 1.15)
    XCTAssertNotNil(state.trailCaptureInfo(info, up: up).stereo?.invalidationReason)
    state.beginTrailCapture()
    XCTAssertNil(state.trailCaptureInfo(info, up: up).stereo)
    let camera = simd_float4x4(columns: (
      SIMD4(1, 0, 0, 0), SIMD4(0, 0.8, -0.6, 0), SIMD4(0, 0.6, 0.8, 0), SIMD4(0, 1, 0, 1)))
    let scan = try XCTUnwrap(MatScanSnapshot(camera: camera, a: SIMD3(0, 0, -2), position: .trail))
    state.prepareHorizontal(.range, options: GameOptions(), scan: scan)
    state.beginTrailCapture()
    state.applyTrailStereo(trial)
    XCTAssertNil(state.trailCaptureInfo(info, up: up).stereo)
    XCTAssertNotNil(state.trailCaptureInfo(info, up: up).groundScan)
    XCTAssertFalse(state.trailStereoBlocking)
  }

  #if targetEnvironment(simulator)
    @MainActor func testTrailARAppliesOnlyVerifiedGeometryAndArchivesBothSources() throws {
      let (state, _, info) = trailStereoFixture()
      let scan = MatScanSnapshot.example(position: .trail)
      let trial = StereoTrial.arExample(position: .trail)
      state.pendingTrailScan = scan
      state.beginTrailCapture()
      state.calibration.up = scan.sensorUp
      let saved = SideLensHeight.load(.trail)
      state.applyTrailStereo(trial)
      XCTAssertEqual(state.trailStereoState, .verified)
      XCTAssertEqual(state.trailSourceName, "AR")
      XCTAssertEqual(state.calibration.height, scan.heightMeters, accuracy: 0.000001)
      let focal = try XCTUnwrap(state.trailStereo?.focalPixels)
      XCTAssertEqual(state.calibration.focal, focal / 2)
      XCTAssertEqual(SideLensHeight.load(.trail), saved)
      XCTAssertNil(state.calibration.matStart)
      let unlocated = state.trailCaptureInfo(info, up: scan.sensorUp)
      XCTAssertNil(unlocated.stereo?.address)

      var placement = state.calibration
      placement.ball = Pixel(479.5, 269.5)
      placement.matStart = Pixel(479.5, 350)
      placement.target = Pixel(479.5, 150)
      let capture = state.trailCaptureInfo(info, up: scan.sensorUp, placement: placement)
      let decoded = try JSONDecoder().decode(CaptureInfo.self, from: JSONEncoder().encode(capture))
      let mount = try XCTUnwrap(decoded.stereo)
      XCTAssertTrue(mount.trial.isAR)
      XCTAssertTrue(mount.trial.pairs.isEmpty)
      XCTAssertEqual(mount.trial.id, trial.id)
      XCTAssertEqual(mount.manualHeightMeters, 1.05)
      XCTAssertEqual(decoded.groundScan, scan.features(up: scan.sensorUp))
      let space = try XCTUnwrap(SwingSpace.verified(mount))
      XCTAssertEqual(space.height, scan.heightMeters, accuracy: 0.000001)
      XCTAssertNotNil(space.forward)

      state.observeTrailStereo(up: V3(0, 1, 0), info: info)
      state.observeTrailStereo(up: scan.sensorUp, info: info)
      XCTAssertTrue(state.trailStereoBlocking)
      XCTAssertEqual(state.calibration.height, 1.05)
      XCTAssertEqual(state.calibration.focal, 660)
      let expired = state.trailCaptureInfo(info, up: scan.sensorUp)
      XCTAssertNil(expired.groundScan)
      XCTAssertNil(expired.stereo?.heightMeters)
      XCTAssertNotNil(SwingSpace.verified(mount))
    }

    @MainActor func testTrailARFailureManualAndStereoRetryKeepSeparateEvidence() throws {
      let (state, stereo, info) = trailStereoFixture()
      let scan = MatScanSnapshot.example(position: .trail)
      state.pendingTrailScan = scan
      state.beginTrailCapture()
      state.calibration.up = scan.sensorUp
      var failed = StereoTrial.arExample(position: .trail)
      failed.handoff = StereoHandoffResult(reason: "No match")
      state.applyTrailStereo(failed)
      XCTAssertTrue(state.trailStereoBlocking)
      XCTAssertEqual(state.calibration.height, 1.05)
      state.useTrailManualHeight(1.18)
      XCTAssertEqual(state.trailStereoState, .manual)
      let manual = state.trailCaptureInfo(info, up: scan.sensorUp)
      XCTAssertEqual(manual.groundScan, scan.features(up: scan.sensorUp))
      XCTAssertEqual(manual.stereo?.trial.id, failed.id)
      XCTAssertNil(manual.stereo?.heightMeters)
      state.retryTrailStereo()
      state.calibration.up = V3(0, 0.8, -0.6)
      state.applyTrailStereo(stereo)
      let next = state.trailCaptureInfo(info, up: state.calibration.up)
      XCTAssertEqual(next.stereo?.trial.id, stereo.id)
      XCTAssertEqual(next.stereo?.manualHeightMeters, 1.18)
      XCTAssertNil(next.groundScan)
      XCTAssertEqual(state.trailSourceName, "Stereo")
    }

    @MainActor func testTrailARCannotApplyWithoutMatchingScan() {
      let (state, _, _) = trailStereoFixture()
      let scan = MatScanSnapshot.example(position: .trail)
      state.calibration.up = scan.sensorUp
      state.applyTrailStereo(.arExample(position: .trail))
      XCTAssertTrue(state.trailStereoBlocking)
      XCTAssertNil(state.trailStereo?.heightMeters)
      XCTAssertEqual(state.calibration.height, 1.05)

      state.pendingTrailScan = scan
      state.beginTrailCapture()
      var trial = StereoTrial.arExample(position: .trail)
      if let ar = trial.ar {
        trial.ar = .init(heightMeters: 1.2, up: ar.up, scanPosition: ar.scanPosition, reference: ar.reference)
      }
      state.applyTrailStereo(trial)
      XCTAssertTrue(state.trailStereoBlocking)
      XCTAssertNil(state.trailStereo?.heightMeters)
      XCTAssertEqual(state.calibration.height, 1.05)
    }

    @MainActor func testTrailRescanPreservesRoundAndCancelsStaleCalibration() {
      let (state, trial, _) = trailStereoFixture()
      state.applyTrailStereo(trial)
      state.beginTrailAim(Pixel(460, 360))
      state.calibration.tee = 0.02
      let round = state.round?.id
      state.rescanTrail()
      XCTAssertEqual(state.round?.id, round)
      XCTAssertEqual(state.calibration.tee, 0.02)
      XCTAssertNil(state.calibration.matStart)
      XCTAssertEqual(state.calibration.height, 1.05)
      XCTAssertNil(state.trailStereo)
      XCTAssertTrue(state.trailStereoBlocking)
      state.leave()
      state.finishTrailScan(.example(position: .trail))
      XCTAssertFalse(state.showingTrailScan)
      XCTAssertNil(state.trailStereo)
      XCTAssertEqual(state.trailStereoState, .inactive)
    }
  #endif

  func testTrailChangesWaitForTheSensorAndPreservePendingTeeReset() throws {
    let edits = Camera.ClubEdits()
    XCTAssertTrue(edits.request("Driver", tee: 0.035, reacquire: true))
    // A repeat tap before the next sensor frame must not cancel rearming.
    XCTAssertTrue(edits.request("Driver", tee: 0.035, reacquire: false))
    edits.setCapturing(true)
    XCTAssertTrue(edits.locked)
    XCTAssertFalse(edits.request("7 iron", tee: 0, reacquire: true))
    XCTAssertNil(edits.take())
    edits.setCapturing(false)
    let change = try XCTUnwrap(edits.take())
    XCTAssertEqual(change.club, "Driver")
    XCTAssertEqual(change.tee, 0.035)
    XCTAssertTrue(change.reacquire)
    XCTAssertNil(edits.take())
  }

  func testTrailClearAndSwitchRestoreTeeWithoutChangingAnImpact() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let owner = UUID()
    let session = Session(golferID: owner)
    session.demo = false
    session.phase = .ready
    session.updateTrigger(.waiting)
    XCTAssertTrue(session.applyTee(0, club: "Driver", defaults: defaults))
    session.updateTrigger(.armed)
    XCTAssertTrue(session.selectClub("8 iron", defaults: defaults))
    XCTAssertTrue(session.locatingBall, "Leaving the driver detector requires a new lock even at 0 mm.")
    XCTAssertTrue(session.applyTee(12, club: "8 iron", defaults: defaults))
    session.updateTrigger(.impact)
    XCTAssertFalse(session.canSelectClub)
    XCTAssertNotNil(session.clubSelectionIssue("Driver"))
    XCTAssertFalse(session.selectClub("", defaults: defaults))
    XCTAssertFalse(session.applyTee(35, club: "Driver", defaults: defaults))
    XCTAssertFalse(session.selectDetectedClub("8 iron", defaults: defaults))
    XCTAssertEqual(ClubBag.current(for: owner, defaults: defaults), "8 iron")
    XCTAssertEqual(ClubBag.TeeSetup.trail.saved("Driver", defaults: defaults), 0)
    XCTAssertEqual(session.calibration.tee, 0.012)
    session.updateTrigger(.waiting)
    XCTAssertTrue(session.selectClub("", defaults: defaults))
    XCTAssertEqual(session.calibration.tee, 0)
    XCTAssertEqual(ClubBag.current(for: owner, defaults: defaults), "")
    XCTAssertTrue(session.selectClub("8 iron", defaults: defaults))
    XCTAssertEqual(session.calibration.tee, 0.012)
    XCTAssertNil(defaults.string(forKey: ClubBag.key))
  }

  func testDriverTeeChangeRequiresFreshPlacementAndRespectsImpactLock() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let session = Session()
    session.demo = false
    session.phase = .ready
    session.updateTrigger(.armed)
    session.applyTee(103, club: "Driver", defaults: defaults)
    XCTAssertTrue(session.readyToSwing)
    XCTAssertEqual(session.calibration.tee, 0)
    session.applyTee(35, club: "Driver", defaults: defaults)
    XCTAssertEqual(session.reference.club, "Driver")
    XCTAssertEqual(session.calibration.tee, 0.035, accuracy: 1e-8)
    XCTAssertTrue(session.locatingBall)
    session.updateTrigger(.armed)
    session.applyTee(35, club: "Driver", defaults: defaults)
    XCTAssertTrue(session.readyToSwing)
    session.updateTrigger(.impact)
    session.applyTee(0, club: "7 iron", defaults: defaults)
    XCTAssertEqual(session.reference.club, "Driver")
    XCTAssertEqual(session.calibration.tee, 0.035, accuracy: 1e-8)
    session.updateTrigger(.waiting)
    session.applyTee(0, club: "7 iron", defaults: defaults)
    XCTAssertEqual(session.reference.club, "7 iron")
    XCTAssertEqual(session.calibration.tee, 0)
  }

  func testLiveClubSelectionAndImpactLock() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    let file = URL.temporaryDirectory.appendingPathComponent(name)
    defer {
      defaults.removePersistentDomain(forName: name)
      try? FileManager.default.removeItem(at: file)
    }
    try "SW 56°\n".write(to: file, atomically: true, encoding: .utf8)
    XCTAssertEqual(ClubBag.current(defaults: defaults, preset: file), "SW 56°")
    let session = Session()
    session.demo = false
    session.selectClub("SW 56°", defaults: defaults)
    XCTAssertEqual(session.reference.club, "SW 56°")
    session.phase = .ready
    session.updateTrigger(.armed)
    session.selectClub("6 iron", defaults: defaults)
    XCTAssertEqual(ClubBag.current(defaults: defaults, preset: file), "6 iron")
    session.updateTrigger(.impact)
    session.selectClub("Driver", defaults: defaults)
    XCTAssertEqual(session.reference.club, "6 iron")
    session.updateTrigger(.waiting)
    session.selectClub("invalid", defaults: defaults)
    XCTAssertEqual(session.reference.club, "6 iron")
    session.selectClub("", defaults: defaults)
    XCTAssertEqual(ClubBag.current(defaults: defaults, preset: file), "")
  }
}

extension GameTests {
  func testCameraAndStorageBeforeRecording() throws {
    let floor = CaptureReadiness.minimumBytes
    XCTAssertThrowsError(try CaptureReadiness.check(cameraAllowed: false, free: floor * 3))
    XCTAssertThrowsError(try CaptureReadiness.check(cameraAllowed: true, free: floor - 1))
    XCTAssertNoThrow(try CaptureReadiness.check(cameraAllowed: true, free: floor))
  }

  @MainActor func testFoamClubEligibilityMatchesThePackagedAdapter() {
    let delivery = ClubImpact.Delivery(speed: 84, path: 2, attack: -4, speedError: 4, count: 10)
    let clubs = ClubBag.groups.flatMap(\.clubs)
    XCTAssertEqual(clubs.count, 39)
    XCTAssertEqual(clubs.filter(ClubBag.foamPlayable).count, 24)
    for club in clubs {
      let launch = ClubImpact.launch(club: club, delivery: delivery, elevation: 22.654, direction: 0.410)
      XCTAssertEqual(ClubBag.foamPlayable(club), launch != nil, club)
    }
    let session = Session()
    session.demo = false
    session.prepareHorizontal(.range, options: GameOptions())
    session.calibration.foam = PracticeBall()
    session.reference.club = "3 hybrid"
    XCTAssertTrue(session.trailScoringIssue?.contains("review-only") == true)
    session.round = RoundRecord(.shotLab, camera: .horizontal)
    XCTAssertNil(session.trailScoringIssue)
    session.round = RoundRecord(.range, camera: .horizontal)
    session.reference.club = "Driver"
    session.phase = .ready
    session.updateTrigger(.waiting)
    XCTAssertNotNil(session.clubSelectionIssue("3 hybrid"))
    XCTAssertFalse(session.selectClub(""))
    XCTAssertFalse(session.selectClub("3 hybrid"))
    XCTAssertFalse(session.selectDetectedClub("3 hybrid"))
    XCTAssertEqual(session.reference.club, "Driver")
  }

  func testFoamImpactUsesAnglesAndDeliveryOnly() throws {
    // Paired simulator fixture, 84 mph 6i, path +2, attack -4, 28.5° loft, square face.
    let delivery = ClubImpact.Delivery(speed: 84, path: 2, attack: -4, speedError: 4, count: 10)
    let shot = try XCTUnwrap(ClubImpact.launch(
      club: "6 iron", delivery: delivery, elevation: 22.654, direction: 0.410))
    // The shared solver predicts a new regulation launch, including its angles.
    XCTAssertEqual(shot.mph, 109.6520, accuracy: 0.001)
    XCTAssertEqual(shot.rpm, 4752.84, accuracy: 0.1)
    XCTAssertEqual(shot.axis, -3.5758, accuracy: 0.001)
    XCTAssertEqual(shot.elevation, 23.5381, accuracy: 0.001)
    XCTAssertEqual(shot.direction, 0.3526, accuracy: 0.001)
    XCTAssertNil(ClubImpact.launch(
      club: "3 hybrid", delivery: delivery, elevation: 22.654, direction: 0.410))
    // A JS exception on an unsupported delivery must not poison subsequent shots.
    XCTAssertEqual(ClubImpact.launch(
      club: "6 iron", delivery: delivery, elevation: 22.654, direction: 0.410), shot)
    let wedge = try XCTUnwrap(ClubImpact.launch(
      club: "SW", delivery: delivery, elevation: 30, direction: 0))
    XCTAssertEqual(ClubImpact.launch(
      club: "SW 56°", delivery: delivery, elevation: 30, direction: 0), wedge)
    for club in ClubBag.groups.flatMap(\.clubs) {
      XCTAssertNotNil(ClubImpact.headMass(club), club)
    }
    XCTAssertNil(ClubImpact.launch(club: "", delivery: delivery, elevation: 20, direction: 0))
    XCTAssertNil(ClubImpact.launch(club: "PW", delivery: delivery, elevation: .nan, direction: 0))
    XCTAssertNil(ClubImpact.launch(club: "PW", delivery: delivery, elevation: 25, direction: 30))
  }

  @MainActor func testFoamScoringRequiresReliableDelivery() async throws {
    let state = Session()
    state.begin(.range)
    let room = try XCTUnwrap(state.round)
    var shot = Shot(calibration: try Assets.replay("Foam/"), capture: FlightMovie.format,
                    reference: Reference(club: "6 iron"))
    defer {
      try? FileManager.default.removeItem(at: shot.folder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(room.id.uuidString + ".json"))
    }
    try state.link(&shot)
    func analyze(_ speed: Double, error: Double) -> Analysis {
      let launch = Launch(mph: speed, elevation: 22.654, direction: 0.410,
                          impactSeconds: 0.12, medianPixelError: 0.4)
      let result = Analysis(times: [], track: [], launch: launch, status: "Test",
        spin: SpinReading(source: .optical, rpm: speed * 45, axisDegrees: 2, reason: "Test"))
      return ClubLab.project(result, club: "6 iron",
        delivery: .init(speed: 84, path: 2, attack: -4, speedError: error, count: 10))
    }
    shot.analysis = analyze(30, error: 4)
    let launch = try XCTUnwrap(shot.launchForPlay)
    shot.analysis = analyze(90, error: 4)
    XCTAssertEqual(shot.launchForPlay, launch)
    let stroke = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "6 iron", launch: launch,
      aim: 0, wind: 0, bearing: 0, start: [0, 0], first: [130, 0], end: [135, 0],
      lie: "fairway", land: "fairway", penalty: false, putts: nil, picked: false, remaining: 10,
      carry: 130, total: 135, peak: 29, hang: 6, time: 7, trace: [[0, 0, 0, 0], [7, 135, 0, 0]])
    let checkpoint = GameCheckpoint(number: 1, strokes: 0, scores: [], pos: [0, 0],
                                    aim: 0, wind: 0, bearing: 0)
    let event = GameEvent(action: .shot, state: checkpoint, shot: stroke)
    shot.analysis = analyze(90, error: 8.1)
    XCTAssertNil(shot.launchForPlay)
    XCTAssertNil(shot.carry)
    XCTAssertEqual(shot.analysis?.launch?.mph, 90)
    state.replace(shot)
    do {
      try await state.accept(event, in: room.id)
      XCTFail("Uncertain delivery scored")
    } catch {}
    XCTAssertNil(state.round?.checkpoint)
    XCTAssertNil(state.currentShots.first?.game)
    shot.analysis = analyze(90, error: 8)
    state.replace(shot)
    try await state.accept(event, in: room.id)
    let saved = try XCTUnwrap(Store.list().first { $0.id == shot.id })
    XCTAssertEqual(saved.game?.launch, launch)
    XCTAssertEqual(saved.analysis?.projectionClub, "6 iron")
    XCTAssertEqual(saved.analysis?.clubDelivery?.speed, 84)
    XCTAssertEqual(saved.analysis?.regulationProjection?.modelVersion, ClubImpact.version)
    XCTAssertEqual(saved.analysis?.regulationProjection?.engine, "Dimple engine v1")
    XCTAssertEqual(saved.analysis?.launch?.elevation, 22.654)
    XCTAssertEqual(saved.analysis?.launch?.direction, 0.410)
    XCTAssertNotEqual(saved.game?.launch.loft, saved.analysis?.launch?.elevation)
  }
}

extension GameTests {
  func testRoundOptionsAndLegacyDefaults() throws {
    let map = GameMap.courses[0]
    let legacy = try JSONDecoder().decode(
      RoundRecord.self, from: JSONEncoder().encode(RoundRecord(map)))
    XCTAssertNil(legacy.options)
    XCTAssertEqual(legacy.holeNumbers, Array(1...18))
    XCTAssertEqual(GameOptions.Holes.front.numbers, Array(1...9))
    XCTAssertThrowsError(try GameOptions(windMPH: 36).validate(for: map))
    XCTAssertThrowsError(try GameOptions(altitudeMeters: 4600).validate(for: map))
    XCTAssertThrowsError(try GameOptions(targetYards: 130).validate(for: .closest))
    XCTAssertNoThrow(try GameOptions(targetYards: 125).validate(for: .closest))
  }

  @MainActor func testBackNineCompletesOnlyAfterAcceptingFinalStroke() async throws {
    let state = Session()
    let options = GameOptions(
      holes: .back, mulligans: false, windMPH: 8, windDegrees: 90, altitudeMeters: 1200)
    var room = RoundRecord(GameMap.courses[0], options: options)
    defer {
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(room.id.uuidString + ".json"))
    }
    XCTAssertEqual(room.currentHole, 10)
    let data = Data(try state.initialGameOptions(room).utf8)
    let settings = try JSONSerialization.jsonObject(with: data) as? [String: Any]
    XCTAssertEqual(settings?["holes"] as? [Int], Array(10...18))
    XCTAssertEqual(settings?["mulligans"] as? Bool, false)
    XCTAssertEqual(settings?["altitudeMeters"] as? Int, 1200)
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    shot.roundID = room.id
    shot.hole = 18
    let stroke = GameStroke(
      id: shot.id, source: .capture, hole: 18, stroke: 3, club: "Wedge",
      launch: GameLaunch(speed: 50, loft: 32, direction: 0, spin: 5700, axis: 0),
      aim: .pi / 2, wind: 8, bearing: 1, start: [3, 2], first: [3, 52], end: [3, 55],
      lie: "green", land: "green", penalty: false, putts: 2, picked: false, remaining: 7,
      carry: 50, total: 53, peak: 12, hang: 3, time: 4,
      trace: [[0, 3, 2, 0], [4, 3, 55, 0]], aimDistance: 90, altitude: 1200)
    XCTAssertEqual(stroke.signedOffline(at: [1, 50]), 2, accuracy: 0.0001)
    XCTAssertEqual(stroke.signedOffline(at: [8, 50]), -5, accuracy: 0.0001)
    shot.game = stroke
    var scores = Array<Int?>(repeating: nil, count: 18)
    for i in 9..<17 { scores[i] = 4 }
    var pending = GameCheckpoint(
      number: 18, strokes: 2, scores: scores, pos: [3, 2], aim: .pi / 2, wind: 8,
      bearing: 1, pending: shot.id, aimDistance: 90, altitude: 1200)
    room.checkpoint = pending
    state.saved = [shot]
    state.open(room)
    pending.pending = nil
    do {
      try await state.accept(GameEvent(action: .mulligan, state: pending, shot: nil), in: room.id)
      XCTFail("The round disabled mulligans")
    } catch {}
    XCTAssertEqual(state.round?.checkpoint?.pending, shot.id)
    do {
      try await state.accept(GameEvent(action: .complete, state: pending, shot: nil), in: room.id)
      XCTFail("The score did not include the final putts")
    } catch {}
    XCTAssertNil(state.round?.ended)
    pending.scores[17] = 5
    try await state.accept(GameEvent(action: .complete, state: pending, shot: nil), in: room.id)
    let saved = try XCTUnwrap(RoundRecord.list().first { $0.id == room.id })
    XCTAssertEqual(saved.options, options)
    XCTAssertNotNil(saved.ended)
    XCTAssertNil(saved.checkpoint?.pending)
    XCTAssertEqual(saved.checkpoint?.scores, pending.scores)
    XCTAssertEqual(saved.checkpoint?.aimDistance, 90)
  }
}
