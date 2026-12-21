import AVFoundation
import SwiftUI
import simd
import XCTest

@testable import SwingScope

final class PortraitAnalysisTests: XCTestCase {
  func testReviewOpensNearLastSeenBallUsingMovieClock() {
    let times = (0..<50).map { Double($0) * 0.01 + ($0 >= 12 ? 0.04 : 0) }
    var take = FullSwingClip.Automatic(
      session: UUID(), sequence: 1, detectedAt: Date(), offsetSeconds: 0.392, coverSeconds: 0.138)
    func start(_ result: Int? = nil) -> PortraitReviewStart {
      PortraitReviewStart(times: times, automatic: take, resultFrame: result)
    }
    XCTAssertEqual(start().frame, 21)
    XCTAssertEqual(start().coverMilliseconds, 138)
    XCTAssertEqual(start(24).frame, 24)
    XCTAssertNil(start(24).coverMilliseconds)
    take.coverSeconds = 0.04
    XCTAssertNil(start().coverMilliseconds)
    XCTAssertEqual(start().frame, 35)
    take.coverSeconds = 0.6
    XCTAssertNil(start().coverMilliseconds)
    take.offsetSeconds = 1
    XCTAssertEqual(start().frame, 25)
    take.offsetSeconds = 0
    XCTAssertEqual(start().frame, 6)
    take.offsetSeconds = times.last
    XCTAssertEqual(start().frame, 40)
  }

  func testReviewGuardsMinimumAnalysisWindowAndManualKeeps() {
    let times = (0..<16).map { Double($0) / 240 }
    XCTAssertEqual(PortraitReviewStart(times: times, automatic: nil, resultFrame: nil).frame, 6)
    let manual = FullSwingClip.Automatic(
      session: UUID(), sequence: 1, detectedAt: nil, offsetSeconds: 0.25, coverSeconds: 0.20)
    let start = PortraitReviewStart(
      times: (0..<80).map { Double($0) / 240 }, automatic: manual, resultFrame: nil)
    XCTAssertEqual(start.frame, 40)
    XCTAssertNil(start.coverMilliseconds)
  }

  func testReviewRetryRequiresAnObservedDepartureAtCoverOnset() throws {
    let times = (0..<150).map { Double($0) / 240 }
    let onset = times[60]
    let hint = times[93]
    let cover = hint - onset
    func retry(change: Int, end: Int = 150, duration: Double? = nil) -> (frame: Int, onset: Double)? {
      let frames = times.indices.map { [UInt8((change..<end).contains($0) ? 10 : 200)] }
      return PortraitAnalysis.reviewDeparture(
        frames, times: times, hint: hint, cover: duration ?? cover)
    }
    let retryFrame = try XCTUnwrap(retry(change: 61))
    XCTAssertEqual(retryFrame.onset, onset, accuracy: 1e-9)
    XCTAssertLessThanOrEqual(abs(retryFrame.frame - 60), 1)
    XCTAssertNil(retry(change: 61, end: 63))
    XCTAssertNil(retry(change: 93))
    XCTAssertNil(retry(change: 45))
    XCTAssertNil(retry(change: 61, duration: 0.040))
    XCTAssertNil(retry(change: 61, duration: 0.36))
    XCTAssertNil(retry(change: 61, duration: .nan))
  }

  func testReviewRetryNeedsConsistentContactAndAnExtraObservation() {
    func accepts(
      observations: Int = 4, conflict: Bool = false, delay: Double = 0, elevation: Double = 22
    ) -> Bool {
      let ball = PortraitContact.Flight(
        seconds: 1 + delay, uncertainty: 0.001, observations: observations, hiddenFrames: 1,
        medianErrorPixels: 0.2)
      let fit = PortraitContact(ball: ball, clubSeconds: nil, soundSeconds: nil,
        seconds: ball.seconds, uncertainty: ball.uncertainty, conflict: conflict)
      return PortraitAnalysis.supportsReviewTrack(contact: fit, frameTime: 1 + 1.0 / 240,
        onset: 1, elevation: elevation)
    }
    XCTAssertTrue(accepts())
    XCTAssertFalse(accepts(observations: 3))
    XCTAssertFalse(accepts(conflict: true))
    XCTAssertFalse(accepts(delay: 2.0 / 240))
    XCTAssertFalse(accepts(elevation: -1))
    XCTAssertFalse(accepts(elevation: .nan))
    XCTAssertFalse(PortraitAnalysis.supportsReviewTrack(
      contact: nil, frameTime: 1, onset: 1, elevation: 22))
  }

  func testLongCoverIncludesEarlyAndLateImpactButExcludesUnrelatedMotion() throws {
    var capture = FullSwingClip.Automatic(
      session: UUID(), sequence: 1, detectedAt: Date(), offsetSeconds: 1)
    let times = [0.68, 0.78, 0.81, 0.89, 0.99, 1.03, 1.06]
    func window(_ record: FullSwingClip.Automatic) throws -> Set<Int> {
      let saved = try JSONEncoder().encode(record)
      let loaded = try JSONDecoder().decode(FullSwingClip.Automatic.self, from: saved)
      return PortraitAnalysis.searchFrames(
        times: times, at: try XCTUnwrap(loaded.offsetSeconds), coverSeconds: loaded.coverSeconds)
    }
    XCTAssertEqual(try window(capture), [4, 5])
    capture.coverSeconds = 0.20
    XCTAssertEqual(try window(capture), [1, 2, 3, 4, 5])
    for invalid in [-0.1, 0.6] {
      capture.coverSeconds = invalid
      XCTAssertEqual(try window(capture), [4, 5])
    }
  }

  func testImpactUsesThreeDimensionalSpinLoftAndSignedPath() throws {
    let data = ImpactReading(ball: 104.1, speed: 78.3, loft: 26, attack: -3.4, face: 2.4, path: -5.4)
    XCTAssertEqual(try XCTUnwrap(data.spinLoft), 30.4, accuracy: 0.05)
    XCTAssertEqual(try XCTUnwrap(data.smash), 1.33, accuracy: 0.005)
    XCTAssertEqual(ImpactReading.angle(data.relative, lateral: true), "7.8° R")
    XCTAssertEqual(ImpactReading.angle(data.path, lateral: true), "5.4° L")
    let partial = ImpactReading(ball: 94, speed: 0, loft: 29, attack: 1)
    XCTAssertNil(partial.smash)
    XCTAssertNil(partial.spinLoft)
    XCTAssertNil(partial.relative)
  }

  func testTakeawayStopsAtShadowAndDoesNotFollowClothing() {
    let ball = Pixel(300, 640)
    func trail(_ points: [Pixel]) -> [ClubTrack.Sample] {
      ClubTrack.movingTakeaway(points.enumerated().map {
        ClubTrack.Sample(point: $0.element, time: Double($0.offset) / 240, takeaway: true)
      }, ball: ball)
    }
    let path = (0..<22).map { Pixel(300 - Double($0) * 5, 640) }
    XCTAssertEqual(trail(path + [Pixel(220, 640)]).count, path.count)
    XCTAssertEqual(trail(path + [Pixel(183, 750)]).count, path.count)
    XCTAssertTrue(trail(Array(repeating: ball, count: 40)).isEmpty)
    XCTAssertLessThan(trail(path + Array(repeating: path.last!, count: 40)).count, 25)
  }

  func testPortraitRimRequiresMotionAndAdjacentEvidence() {
    let luma = [UInt8](repeating: 24, count: 540 * 960)
    let p = Pixel(301, 690)
    XCTAssertNil(ClubTrack.movingEdge(near: p, luma: luma, background: luma, width: 540))
    let edge = ClubTrack.Edge(center: p, slope: 0.25)
    let first = ClubTrack.Sample(point: p, time: 0, edge: edge)
    XCTAssertNil(ClubTrack.consistentEdges([first])[0].edge)
    let q = Pixel(312, 680)
    let next = ClubTrack.Sample(point: q, time: 1.0 / 240, edge: .init(center: q, slope: 0.25))
    XCTAssertNotNil(ClubTrack.consistentEdges([first, next])[0].edge)
  }

  private func clip(
    club: String = "7 iron", readout: Double? = 0.0025, tee: Int = 0,
    view: FullSwingViewpoint = .trailArm
  ) throws -> FullSwingClip {
    let pitch = 3.0 * Double.pi / 180
    let up = V3(-cos(pitch), 0, -sin(pitch))
    // Independently project a ball and target 1.5 m apart in the upright preview.
    let marks = [
      Pixel(397.8596949 / 540, 678.8806755 / 960),
      Pixel(350.4357797 / 540, 595.5297019 / 960),
    ]
    let fix = try FullSwingAlignment(
      viewpoint: .trailArm, marks: marks, up: up,
      focal: 677.2727, lensCM: 90, teeMM: 0)
    return FullSwingClip(
      id: UUID(), requestedAt: Date(), club: club, mount: view.mount,
      capture: CaptureInfo(
        fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Synthetic test", demo: false),
      viewpoint: view, lensCM: 90, teeMM: tee, alignment: fix, focalPixels: 1354.5454,
      upRaw: [up.x, up.y, up.z], configuredReadoutSeconds: readout)
  }

  @MainActor func testPortraitRoutingAndUnchangedLegacyRoundBeforeStart() throws {
    XCTAssertEqual(PortraitPlay(map: nil).mode, .practice)
    for map in [GameMap.range, .closest, .shotLab] + GameMap.courses {
      let fresh = PortraitPlay(map: map)
      XCTAssertEqual(fresh.gameMap?.id, map.id)
      XCTAssertNil(fresh.session.round)
      let legacy = RoundRecord(map)
      let resumed = PortraitPlay(resume: legacy)
      XCTAssertEqual(resumed.session.round?.id, legacy.id)
      XCTAssertEqual(resumed.gameMap?.id, legacy.mapID)
      XCTAssertNil(resumed.session.round?.portrait)
      XCTAssertEqual(resumed.mode, fresh.mode)
    }
  }

  func testMatCheckRequiresSixConsistentFramesAndResetsOnLostEdges() {
    var check = PortraitMatCheck()
    for drop in [0.89, 0.900, 0.899, 0.903, 0.902, 0.897] {
      check.observe(drop)
      XCTAssertNil(check.meters)
    }
    check.observe(0.901)
    XCTAssertEqual(check.meters ?? 0, 0.9005, accuracy: 0.00001)
    XCTAssertTrue(PortraitHeightSamples.incompatible(lens: 1.0668, drop: 0.90))
    XCTAssertFalse(PortraitHeightSamples.incompatible(lens: 0.9144, drop: 0.90))
    for missing in [nil, Double.nan, 0.29, 1.61] {
      check.observe(missing)
      XCTAssertNil(check.meters)
      for _ in 0..<5 { check.observe(0.90) }
      XCTAssertNil(check.meters)
      check.observe(0.90)
      XCTAssertEqual(check.meters, 0.9)
    }
  }

  func testBehindStripUsesRawPixelsAndRequiresBothEdgesOnANewerFrame() throws {
    let line = PortraitTargetLine(nearRaw: Pixel(839, 269.5), farRaw: Pixel(719, 255))
    let area = PortraitZone(minX: 655, maxX: 904, minY: 145, maxY: 394, targetLine: line)
    let height = try XCTUnwrap(PortraitLensHeight("2.95"))
    var c = Calibration.initial
    c.up = V3(-1, 0, 0)
    c.focal = 680
    c.ball = area.center
    c.matStart = line.nearRaw
    c.target = line.farRaw
    let forward = try PortraitGeometry.zoneForward(line, up: c.up, focal: c.focal, lensCM: 90)
    // Project a dark strip parallel to the camera on a level floor. In raw
    // sensor space its edges converge toward decreasing x, not decreasing y.
    func fit(shift: Double, both: Bool) throws -> MatStrip? {
      let context = try XCTUnwrap(CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
        bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
      let gray = try XCTUnwrap(context.data).assumingMemoryBound(to: UInt8.self)
      for x in 0..<960 {
        let half = (Double(x) - 479.5) * 0.30
        for y in 0..<540 {
          let lateral = Double(y) - 269.5 - shift
          gray[960 * y + x] = lateral < half && (!both || lateral > -half) ? 70 : 90
        }
      }
      return MatStrip.fitPortrait(try XCTUnwrap(context.makeImage()), calibration: c, forward: forward)
    }
    let strip = try XCTUnwrap(fit(shift: 0, both: true))
    XCTAssertNil(try fit(shift: 0, both: false))
    XCTAssertGreaterThan(strip.center.near.x, strip.center.far.x)
    XCTAssertLessThan(strip.center.degrees, -2)
    let shown = PortraitStripPreview(strip: strip, sampleTime: 1, zone: area, height: height, club: "PW")
    XCTAssertNil(shown.confirmedLine(strip, at: 1))
    let fresh = try XCTUnwrap(fit(shift: 0, both: true))
    let target = try XCTUnwrap(shown.confirmedLine(fresh, at: 1.1))
    XCTAssertEqual(try PortraitGeometry.floorAimDegrees(target, up: c.up, focal: c.focal, lensCM: 90),
      0, accuracy: 1.0)
    XCTAssertEqual(area.targetLine, line)
    let shifted = try XCTUnwrap(fit(shift: 15, both: true))
    XCTAssertNil(shown.confirmedLine(shifted, at: 1.2), "Gravity cannot detect a sideways shift")

    func valid(_ zone: PortraitZone, _ calibration: Calibration, _ up: V3, _ club: String = "PW") -> Bool {
      shown.matches(zone, calibration: calibration, up: up, height: height, club: club)
    }
    XCTAssertTrue(valid(area, c, c.up))
    XCTAssertFalse(valid(area, c, V3(-1, 0.02, 0)))
    XCTAssertFalse(valid(area, c, c.up, "Driver"))
    XCTAssertFalse(shown.matches(area, calibration: c, up: c.up, height: PortraitLensHeight("2.96"), club: "PW"))
    let resized = PortraitZone(minX: 656, maxX: 903, minY: 146, maxY: 393, targetLine: line)
    XCTAssertFalse(valid(resized, c, c.up), "A resize can keep the same center")
    var changed = c
    changed.focal += 2
    XCTAssertFalse(valid(area, changed, c.up))
    changed = c
    changed.tee = 0.03
    XCTAssertFalse(valid(area, changed, c.up))
  }

  func testMatConfirmationRequiresRecentConsistentFrames() {
    var check = PortraitMatCheck()
    for i in 0..<6 { check.observe(0.90, at: Double(i) * 0.10) }
    XCTAssertTrue(check.current(2.95 * 0.3048, at: 0.65))
    XCTAssertFalse(check.current(3.5 * 0.3048, at: 0.65))
    XCTAssertFalse(check.current(0.90, at: 0.49))
    XCTAssertFalse(check.current(0.90, at: 1.01))
    check.observe(0.90, at: 1.1)
    XCTAssertNil(check.meters, "A fresh frame after a stall cannot revive old samples")
    for i in 1...5 { check.observe(0.90, at: 1.1 + Double(i) * 0.10) }
    XCTAssertTrue(check.current(0.90, at: 1.7))
    check.observe(nil, at: 1.8)
    XCTAssertFalse(check.current(0.90, at: 1.9))
  }

  @MainActor func testMatConfirmationCannotChangeSavedHeightWithoutALiveBall() throws {
    let suite = "mat-height-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let initial = try XCTUnwrap(PortraitLensHeight("3.5"))
    let change = try XCTUnwrap(PortraitLensHeight("2.95"))
    let camera = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults)
    camera.setLensHeight(initial)
    let token = camera.matLock
    camera.checkPlacement(nil)
    XCTAssertFalse(camera.confirmMatHeight(change, lock: token))
    XCTAssertFalse(camera.confirmMatHeight(change, lock: camera.matLock))
    XCTAssertEqual(camera.lensHeight, initial)
    XCTAssertEqual(defaults.double(forKey: PortraitLensHeight.key), initial.feet)
  }

  func testScaleReviewReprojectsOnlyAnEligibleClipAndKeepsOriginalSetup() throws {
    let up = V3(-1, 0, 0)
    let line = PortraitTargetLine(nearRaw: Pixel(785.5, 269.5), farRaw: Pixel(650, 269.5))
    let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
    let ball = Pixel(479.5 + 680 * (0.9 - radius) / 2.5, 269.5 - 680 * 0.2 / 2.5)
    let alignment = try PortraitGeometry.zoneAlignment(
      ballRaw: ball, up: up, focal: 680, lensCM: 107, teeMM: 101, targetLine: line)
    let timing = try FullSwingClock(times: (0..<24).map { Double($0) / 240 }, requestedFPS: 240)
    var take = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "PW", mount: .portrait, capture: try clip().capture,
      viewpoint: .trailArm, lensCM: 107, teeMM: 101, alignment: alignment,
      focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil, clock: timing,
      automatic: .init(session: UUID(), sequence: 8, detectedAt: Date(), offsetSeconds: 0.04,
        estimatedTee: true, lensReferenceMeters: 1.0668, ballRaw: ball, zone: zone), golferID: UUID())
    let original = PortraitAnalysis(
      clipID: take.id, model: PortraitAnalysis.version, frame: 9, manual: false,
      addressRefined: true, values: Array(repeating: 80, count: 12),
      track: (7...9).map { [Double($0), 310, 114, 20, 0.8] },
      optical: nil, flight: nil, timingUncertain: true)
    XCTAssertTrue(original.canRecheckScale(take))
    let copy = try original.reviewCopy(take, lensMeters: 0.90, teeMM: 0)
    XCTAssertEqual(copy.movie, take.movie)
    XCTAssertEqual(copy.automatic?.zone, zone)
    XCTAssertEqual(copy.automatic?.offsetSeconds, 0.04)
    XCTAssertEqual(copy.clock?.seconds, timing.seconds)
    XCTAssertEqual(copy.lensCM, 90)
    XCTAssertEqual(copy.teeMM, 0)
    XCTAssertEqual(try PortraitGeometry(copy).eye[0], -2.5, accuracy: 1e-6)
    XCTAssertEqual(take.lensCM, 107)
    XCTAssertEqual(take.teeMM, 101)
    XCTAssertEqual(take.automatic?.lensReferenceMeters, 1.0668)
    XCTAssertEqual(take.automatic?.estimatedTee, true)
    XCTAssertNil(original.projection)
    for (lens, tee) in [(1.0668, 101), (0.01, 0), (0.9, 103), (0.9, -1), (Double.nan, 0)] {
      XCTAssertThrowsError(try original.reviewCopy(take, lensMeters: lens, teeMM: tee))
    }
    take.automatic?.coverSeconds = 0.041
    XCTAssertFalse(original.canRecheckScale(take))
    take.automatic?.coverSeconds = nil
    take.automatic?.reviewOnly = true
    XCTAssertFalse(original.canRecheckScale(take))
    take.automatic?.reviewOnly = nil
    take.mountChanged = true
    XCTAssertFalse(original.canRecheckScale(take))
    take.mountChanged = false
    take.automatic?.zone?.targetLine = nil
    XCTAssertFalse(original.canRecheckScale(take))
  }

  func testConfirmedTeeRequiresIndependentContradictionsToRevoke() {
    var samples = PortraitHeightSamples()
    func observe(_ drop: Double?, _ count: Int = 3) {
      for _ in 0..<count { samples.observe(lens: 1.0668, drop: drop) }
    }
    observe(0.9658)
    XCTAssertEqual(samples.status, .estimated(101))
    observe(0.90)
    observe(nil, 1)
    observe(0.90)
    observe(1.12)
    observe(0.9658)
    observe(0.90, 5)
    XCTAssertEqual(samples.status, .estimated(101))
    observe(0.90, 1)
    XCTAssertEqual(samples.status, .checkHeight)
    XCTAssertNil(samples.status.teeMM)
    observe(1.0668)
    XCTAssertEqual(samples.status, .estimated(0))
  }

  func testSizeWarningRequiresStableIncompatibleDropAndAllowsRecovery() {
    for drop in [0.90, 1.12] {
      var samples = PortraitHeightSamples()
      for d in [drop, drop, .nan, drop, drop + 0.02, drop, drop] {
        samples.observe(lens: 1.07, drop: d)
        XCTAssertEqual(samples.status, .assumed)
      }
      samples.observe(lens: 1.07, drop: drop)
      XCTAssertEqual(samples.status, .checkHeight)
      XCTAssertNil(samples.status.teeMM)
      for _ in 0..<3 { samples.observe(lens: 1.07, drop: 1.035) }
      XCTAssertEqual(samples.status, .estimated(35))
    }
    for drop in [0.95, 1.09] {
      var samples = PortraitHeightSamples()
      for _ in 0..<3 { samples.observe(lens: 1.07, drop: drop) }
      XCTAssertEqual(samples.status, .assumed)
    }
  }

  func testUncertainTrackExplainsSizeMismatchWithoutEnablingFlight() throws {
    let take = try clip()
    let g = try PortraitGeometry(take)
    let distance = hypot(hypot(g.eye[0], g.eye[1]), g.eye[2] - 0.021335)
    let expected = 0.04267 * g.focal / distance
    func result(_ ratio: Double, version: String = PortraitAnalysis.version) -> PortraitAnalysis {
      PortraitAnalysis(
        clipID: take.id, model: version, frame: 9, manual: false,
        addressRefined: true, values: Array(repeating: 80, count: 12),
        track: (7...9).map { [Double($0), 310, 114, expected * ratio, 0.8] },
        optical: nil, flight: nil, timingUncertain: true)
    }
    let large = result(1.31)
    XCTAssertTrue(large.ballSizeMismatch(take))
    XCTAssertNil(large.projection)
    XCTAssertNil(ImpactReading.portrait(large, club: take.club))
    XCTAssertTrue(result(0.39).ballSizeMismatch(take))
    XCTAssertFalse(result(1.29).ballSizeMismatch(take))
    XCTAssertFalse(result(.nan).ballSizeMismatch(take))
    XCTAssertFalse(result(1.5, version: "trail-arm-v6").ballSizeMismatch(take))
    XCTAssertFalse(large.ballSizeMismatch(try clip()))
  }

  func testPortraitReplayUsesUprightCropAndMovieTimes() throws {
    let take = try clip()
    let setup = try PortraitGeometry(take)
    let times = (0..<24).map { Double($0) / 240.0 }
    func replay(_ track: [[Double]]) -> CameraTrace? {
      let result = PortraitAnalysis(
        clipID: take.id, model: PortraitAnalysis.version, frame: 9, manual: true,
        addressRefined: false, values: [80], track: track, optical: nil, flight: nil)
      return CameraTrace(portrait: result, setup: setup, times: times)
    }
    let trace = try XCTUnwrap(replay([[7, 310, 114], [8, 305, 90]]))
    XCTAssertEqual(trace.speed, 80)
    let covered = PortraitAnalysis(
      clipID: take.id, model: PortraitAnalysis.version, frame: 9, manual: false,
      addressRefined: true, values: Array(repeating: 80, count: 12),
      track: [[7, 310, 114], [8, 305, 90]], optical: nil, flight: nil, timingUncertain: true)
    let hidden = try XCTUnwrap(CameraTrace(portrait: covered, setup: setup, times: times))
    XCTAssertNil(hidden.speed)
    XCTAssertEqual(hidden.samples.count, trace.samples.count)
    XCTAssertNil(ImpactReading.portrait(covered, club: take.club))
    let p = Pixel(Double(setup.offset[0] + 310), Double(setup.offset[1] + 114))
    XCTAssertEqual(trace.imageSize, CGSize(width: 540, height: 960))
    XCTAssertEqual(trace.visible(at: times[10]).last?.point, p)
    XCTAssertEqual(
      trace.screen(p, in: CGSize(width: 270, height: 480)),
      CGPoint(x: (p.x + 0.5) / 2, y: (p.y + 0.5) / 2))
    XCTAssertTrue(trace.visible(at: times[8]).isEmpty)
    XCTAssertNil(replay([[7, 310, 114], [7, 305, 90]]))
    XCTAssertNil(replay([[16, 310, 114]]))
    XCTAssertNil(replay([[7, 464, 114]]))
  }

  func testFoamReplayStartsAtRefinedCenterAndKeepsTheGap() throws {
    let take = try clip()
    let setup = try PortraitGeometry(take)
    var times = (0..<30).map { Double($0) / 240 }
    times.removeSubrange(13...15)
    let origin = setup.alignment.ballRaw
    let ball = Pixel(origin.x + 3, origin.y - 2)
    let result = PortraitAnalysis(
      clipID: take.id, model: PortraitAnalysis.foamVersion, frame: 9, manual: false,
      addressRefined: true, values: [34, 25, 0], track: [[9, 240, 110], [10, 236, 65]],
      optical: nil, flight: nil,
      foam: Analysis(times: times, track: [], launch: nil, status: "Unscored"),
      refinedFoamBall: ball)
    let trace = try XCTUnwrap(CameraTrace(portrait: result, setup: setup, times: times))
    XCTAssertEqual(trace.samples.first?.point, Pixel(539 - ball.y, ball.x))
    XCTAssertEqual(try XCTUnwrap(trace.samples.last).time, 16.0 / 240, accuracy: 1e-9)
  }

  func testPortraitClubFollowsMovingHeadAndRejectsBallAlone() throws {
    let address = Pixel(218, 120)
    var frames = Array(repeating: [UInt8](repeating: 120, count: 464 * 192), count: 28)
    var ball = [Int: Pixel]()
    func detect() -> [Int: Pixel] {
      PortraitClubTrace.positions(
        frames: frames, impact: 14, address: address, ball: ball, diameter: 10)
    }
    XCTAssertTrue(detect().isEmpty)
    for i in 14..<24 {
      let y = 120 - (i - 13) * 10
      ball[i] = Pixel(218, Double(y))
      for v in (y - 4)...(y + 4) {
        for u in 214...222 { frames[i][v * 464 + u] = 250 }
      }
    }
    XCTAssertTrue(detect().isEmpty)
    for i in 8...19 {
      let y = 121 - (i - 14) * 8
      for v in (y - 5)...(y + 5) {
        for u in 220...239 { frames[i][v * 464 + u] = (226...233).contains(u) ? 230 : 45 }
      }
    }
    // A dark moving shadow continues beyond the actual head.
    for i in 20...22 {
      let y = 121 - (i - 14) * 8
      for v in (y - 4)...(y + 4) {
        for u in 220...239 { frames[i][v * 464 + u] = 55 }
      }
    }
    let points = detect()
    XCTAssertNil(points[20])
    XCTAssertGreaterThanOrEqual(points.count, 10)
    XCTAssertLessThan(try XCTUnwrap(points[12]).distance(Pixel(229.5, 137)), 2)
    XCTAssertLessThan(try XCTUnwrap(points[17]).distance(Pixel(229.5, 97)), 2)
    XCTAssertNil(points[7])
    frames[14] = []
    XCTAssertTrue(detect().isEmpty)
  }

  #if targetEnvironment(simulator)
    /// Render the same geometry against a known inward-facing 7-iron station.
    /// Optional upright frames from the scene renderer live in the test container only.
    @MainActor func testPortraitAimPreview() throws {
      let up = V3(-0.9914555964, 0, 0.1304446257)
      let zone = PortraitZone.suggested(low: true)
      let anchor = Pixel(zone.displayed.midX, zone.displayed.midY)
      XCTAssertEqual(anchor.y, 0.86, accuracy: 0.012)
      XCTAssertEqual(PortraitZone.suggested(low: false).displayed.midY, 0.75)
      let stripe = PortraitTargetLine(
        nearRaw: Pixel(910.02245, 344.29873), farRaw: Pixel(766.32619, 251.18013))
      for file in ["empty-mat", "address-7i"] {
        let url = URL.documentsDirectory.appending(path: "GuideTest/\(file).png")
        let frame = UIImage(contentsOfFile: url.path)
        let walls = try XCTUnwrap(
          PortraitGeometry.aimLane(
            ball: anchor, line: stripe, up: up, focal: 677.2727, lensCM: 90, teeMM: 0))
        let view = ZStack {
          if let frame { Image(uiImage: frame).resizable() } else { Color.black }
          PortraitAimLane(ball: anchor, walls: walls, marked: true)
          PortraitZoneBox(zone: zone)
        }.frame(width: 360, height: 640)
        let renderer = ImageRenderer(content: view)
        renderer.scale = 3
        let image = try XCTUnwrap(renderer.uiImage)
        XCTAssertEqual(image.cgImage?.width, 1080)
        XCTAssertEqual(image.cgImage?.height, 1920)
        let attachment = XCTAttachment(image: image)
        attachment.name = "Inward guide \(file)"
        attachment.lifetime = .keepAlways
        add(attachment)
        if frame == nil { break }
      }
    }
  #endif

  func testZoneFramingUsesLowerRowAndKeepsUnmarkedLaneOnHeading() throws {
    let f = 677.2727
    XCTAssertEqual(PortraitGeometry.zoneStanceRow, 0.86)
    for tee in [0, 35, 60] {
      let angle = PortraitGeometry.stancePitch(
        focal: f, lensCM: 90, teeMM: tee, row: PortraitGeometry.zoneStanceRow)
      XCTAssertLessThan(angle, -7)
      let tilt = angle * Double.pi / 180
      let up = V3(-cos(tilt), 0, -sin(tilt))
      let guide = try XCTUnwrap(PortraitGeometry.guide(up: up, focal: f, lensCM: 90, teeMM: tee))
      XCTAssertEqual(guide.ball.y, 0.86, accuracy: 1e-7)
      let zone = PortraitZone.drawing(from: guide.ball, to: guide.ball)
      XCTAssertTrue(zone.contains(FullSwingViewpoint.trailArm.rawPoint(guide.ball)))
      let lane = try XCTUnwrap(
        PortraitGeometry.aimLane(
          ball: guide.ball, line: nil, up: up, focal: f, lensCM: 90, teeMM: tee))
      let depth = 8.5 * cos(tilt) + 0.9 * sin(tilt)
      let drop = 0.9 * cos(tilt) - 8.5 * sin(tilt)
      XCTAssertEqual(lane.end.x, 0.5 + f * 0.48 / (540 * depth), accuracy: 1e-7)
      XCTAssertEqual(lane.end.y, 0.5 + f * drop / (960 * depth), accuracy: 1e-7)
    }
  }

  func testAimLaneFollowsInwardAndOutwardFloorMarks() throws {
    // Independent, level camera. A floor seam starts to the left of a teed ball.
    func project(_ depth: Double, _ lateral: Double, _ height: Double = 0) -> Pixel {
      Pixel(0.5 + 680 * lateral / (540 * depth), 0.5 + 680 * (0.90 - height) / (960 * depth))
    }
    let ball = project(2.5, 0.2, radius + 0.035)
    for degrees in [-11.0, 11.0] {
      let a = degrees * Double.pi / 180
      let near = project(2, -0.15)
      let far = project(2 + 1.5 * cos(a), -0.15 + 1.5 * sin(a))
      let view = FullSwingViewpoint.trailArm
      let line = PortraitTargetLine(nearRaw: view.rawPoint(near), farRaw: view.rawPoint(far))
      let lane = try XCTUnwrap(
        PortraitGeometry.aimLane(
          ball: ball, line: line, up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 35))
      let end = project(2.5 + 6 * cos(a), 0.2 + 6 * sin(a))
      XCTAssertLessThan(lane.end.distance(end), 1e-7)
      for (points, side) in [(lane.left, -0.30), (lane.right, 0.30)] {
        XCTAssertEqual(points.count, 4)
        let d = 2.5 - side * sin(a)
        let l = 0.2 + side * cos(a)
        let expected = [
          project(d, l), project(d + 6 * cos(a), l + 6 * sin(a)),
          project(d + 6 * cos(a), l + 6 * sin(a), 0.48), project(d, l, 0.48),
        ]
        for (p, q) in zip(points, expected) { XCTAssertLessThan(p.distance(q), 1e-7) }
      }
    }
  }

  func testAimLaneRejectsInvalidPoseAndKeepsOffscreenEdges() throws {
    let ball = Pixel(0.97, 0.80)
    let lane = try XCTUnwrap(
      PortraitGeometry.aimLane(
        ball: ball, line: nil, up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 0))
    XCTAssertGreaterThan(try XCTUnwrap(lane.right.first).x, 1)
    for invalid in [Pixel(0.5, 0.4), Pixel(.nan, 0.7), Pixel(-0.1, 0.8)] {
      XCTAssertNil(
        PortraitGeometry.aimLane(
          ball: invalid, line: nil, up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 0))
    }
    let mark = Pixel(680, 215)
    XCTAssertNil(
      PortraitGeometry.aimLane(
        ball: ball, line: PortraitTargetLine(nearRaw: mark, farRaw: mark),
        up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 0))
    XCTAssertNil(
      PortraitGeometry.aimLane(
        ball: ball, line: nil, up: .zero, focal: 680, lensCM: 90, teeMM: 0))
  }

  func testLowerFramingKeepsFloorProjectionAndCrop() throws {
    for height in [82, 90, 98] {
      for tee in [0, 35, 60] {
        let f = 677.2727
        let angle = PortraitGeometry.stancePitch(focal: f, lensCM: height, teeMM: tee)
        let tilt = angle * Double.pi / 180
        let up = V3(-cos(tilt), 0, -sin(tilt))
        let guide = try XCTUnwrap(
          PortraitGeometry.guide(up: up, focal: f, lensCM: height, teeMM: tee))
        XCTAssertEqual(guide.ball.y, 0.75, accuracy: 0.0001)
        XCTAssertLessThan(guide.line.y, guide.ball.y)
        let ball = FullSwingViewpoint.trailArm.rawPoint(guide.ball)
        let zone = PortraitZone.drawing(from: guide.ball, to: guide.ball)
        XCTAssertTrue(zone.valid && zone.contains(ball))
        XCTAssertGreaterThan(960 - ball.x, 146)
        if height == 90 { XCTAssertNil(PortraitGeometry.tiltCorrection(up)) }
        let fix = try PortraitGeometry.zoneAlignment(
          ballRaw: ball, up: up, focal: f, lensCM: height, teeMM: tee)
        XCTAssertEqual(fix.radiusMeters, hypot(2.5, 0.48), accuracy: 0.001)
      }
    }
  }

  func testPlacementGuideAndCorrectionsFollowSolverLimits() throws {
    let c = try clip()
    let hint = try XCTUnwrap(
      PortraitGeometry.guide(
        up: V3(c.upRaw), focal: c.focalPixels / 2, lensCM: 90, teeMM: 0))
    let fix = try XCTUnwrap(c.alignment)
    XCTAssertLessThan(FullSwingViewpoint.trailArm.rawPoint(hint.ball).distance(fix.ballRaw), 0.01)
    XCTAssertLessThan(FullSwingViewpoint.trailArm.rawPoint(hint.line).distance(fix.targetRaw), 0.01)
    XCTAssertNil(PortraitGeometry.guide(up: .zero, focal: 677, lensCM: 90, teeMM: 0))
    XCTAssertEqual(FullSwingViewpoint.trailArm.pitch, 0)
    XCTAssertNil(PortraitGeometry.tiltCorrection(V3(c.upRaw)))
    XCTAssertNil(PortraitGeometry.tiltCorrection(V3(-1, 0, 0)))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-0.995, 0, 0.1))).contains("° down"))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-0.995, 0, -0.1))).contains("° up"))
    XCTAssertTrue(
      try XCTUnwrap(PortraitGeometry.tiltCorrection(V3(-0.995, 0.1, 0))).contains("Side lean"))
    func correction(_ back: Double, _ across: Double, _ yaw: Double) -> String {
      PortraitGeometry.correction(height: 90, back: back, across: across, yaw: yaw) ?? ""
    }
    XCTAssertEqual(correction(2.5, -0.48, 0), "")
    XCTAssertTrue(correction(2, -0.48, 0).contains("50 cm farther back"))
    XCTAssertTrue(correction(3, -0.48, 0).contains("50 cm closer"))
    XCTAssertTrue(correction(2.5, -0.3, 0).contains("toward your feet"))
    XCTAssertTrue(correction(2.5, -0.7, 0).contains("toward the ball line"))
    XCTAssertTrue(correction(2.5, -0.48, 0.1).contains("left"))
    XCTAssertTrue(correction(2.5, -0.48, -0.1).contains("right"))
  }

  @MainActor func testBallOnlyCanRecordButCannotScore() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let c = try clip()
    let take = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: c.club, mount: c.mount,
      capture: c.capture, viewpoint: c.viewpoint, lensCM: c.lensCM, teeMM: c.teeMM,
      alignment: nil, focalPixels: c.focalPixels, upRaw: c.upRaw,
      configuredReadoutSeconds: c.configuredReadoutSeconds)
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let play = PortraitPlay()
    let ball = try XCTUnwrap(c.alignment?.ballRaw)
    XCTAssertThrowsError(try play.start(take, recorder: recorder, ballOnly: ball))
    XCTAssertFalse(play.active)
    play.mode = .practice
    XCTAssertThrowsError(try play.start(take, recorder: recorder))
    try play.start(take, recorder: recorder, ballOnly: ball)
    defer { play.pause(recorder) }
    XCTAssertTrue(play.active)
    XCTAssertNil(play.session.round)
    play.receive(.departure(take.id))
    play.receive(.saved(take))
    XCTAssertNil(play.reservation)
    XCTAssertEqual(play.count, 1)
    XCTAssertEqual(play.reads, 0)
    XCTAssertTrue(play.feedback.contains("No target"))
  }

  func testUnsupportedClubStoresOnlyGeometricLaunchAndNeverProjects() throws {
    var take = try clip(club: "2 hybrid", readout: 0)
    let g = try PortraitGeometry(take)
    let frames = Array(repeating: [UInt8](repeating: 0, count: 464 * 192), count: 16)
    var candidates = Array(repeating: [[Double]](), count: 16)
    // Project one finite flight into the calibrated crop. No forest is needed.
    for i in 7..<14 {
      let t = Double(i - 6) / 240
      let dt = t * (1 - 0.003 * hypot(40.0, 10.0) * t)
      let p = V3(40 * dt, 0, radius + 10 * dt - 4.903325 * t * t) - V3(g.eye)
      let camera = g.matrix.map { simd_dot(V3($0), p) }
      let x = 269.5 + g.focal * camera[0] / camera[2] - Double(g.offset[0])
      let y = 479.5 - g.focal * camera[1] / camera[2] - Double(g.offset[1])
      candidates[i] = [[x, y, 2 * radius * g.focal / camera[2], 1]]
    }
    let fit = try XCTUnwrap(PortraitSolver.solve(
      frames: frames, candidates: candidates, address: g.address, eye: g.eye, matrix: g.matrix,
      focal: g.focal, offset: g.offset, scan: 0, exposure: 0.001, club: g.club, teeMM: 0,
      launchOnly: true))
    XCTAssertEqual(fit.values.count, 3)
    XCTAssertEqual(fit.values[0], hypot(40.0, 10.0) / 0.44704, accuracy: 1)
    XCTAssertTrue(fit.station.isEmpty)
    XCTAssertNil(try PortraitAnalysis.project(fit.values))
    take.clock = try FullSwingClock(times: (0..<16).map { Double($0) / 240 }, requestedFPS: 240)
    let record = PortraitAnalysis(clipID: take.id, model: PortraitAnalysis.version(for: take),
      frame: 6, manual: false, addressRefined: false, values: fit.values,
      track: fit.track, optical: nil, flight: nil)
    let fm = FileManager.default
    try fm.createDirectory(at: take.folder, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: take.folder) }
    let bytes = try JSONEncoder().encode(record)
    let legacyURL = take.folder.appending(path: "trail-arm-ball-v1.json")
    let old = String(decoding: bytes, as: UTF8.self).replacingOccurrences(
      of: PortraitAnalysis.launchVersion, with: "trail-arm-ball-v1")
    try Data(old.utf8).write(to: legacyURL)
    XCTAssertTrue(try XCTUnwrap(PortraitAnalysis.saved(take)).launchOnly)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), legacyURL)
    let v2 = take.folder.appending(path: "trail-arm-ball-v2.json")
    try Data(old.replacingOccurrences(of: "trail-arm-ball-v1", with: "trail-arm-ball-v2").utf8)
      .write(to: v2)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), v2)
    XCTAssertNotEqual(PortraitAnalysis.url(take), v2)
    try bytes.write(to: PortraitAnalysis.url(take))
    let loaded = try XCTUnwrap(PortraitAnalysis.saved(take))
    XCTAssertTrue(loaded.launchOnly)
    XCTAssertEqual(loaded.values, fit.values)
    XCTAssertNil(loaded.projection)
    XCTAssertNil(ImpactReading.portrait(loaded, club: take.club))
    XCTAssertNil(SharedImpactCapture.behind(loaded, club: take.club))
  }

  func testTrailArmGeometryAndCameraChecks() throws {
    let g = try PortraitGeometry(clip())
    XCTAssertEqual(g.club, "7i")
    XCTAssertEqual(g.eye[0], -2.5, accuracy: 1e-5)
    XCTAssertEqual(g.eye[1], -0.48, accuracy: 1e-5)
    XCTAssertEqual(g.eye[2], 0.90, accuracy: 1e-5)
    XCTAssertEqual(g.matrix[0][1], 1, accuracy: 1e-5)
    XCTAssertEqual(g.offset, [76, 532])
    XCTAssertEqual(g.scan, 0.0025)
    XCTAssertEqual(try PortraitGeometry(clip(readout: nil)).scan, 0)
    XCTAssertThrowsError(try PortraitGeometry(clip(view: .rear)))
    XCTAssertThrowsError(try PortraitGeometry(clip(readout: -0.004)))
    XCTAssertThrowsError(try PortraitGeometry(clip(readout: 0.005)))
    XCTAssertEqual(try PortraitGeometry(clip(club: "Driver")).teeMM, 0)
    XCTAssertEqual(try PortraitGeometry(clip(club: "4 hybrid")).club, "4 hybrid")
    XCTAssertThrowsError(try PortraitGeometry(clip(club: "unlisted")))
    var foam = try clip(club: "4 hybrid")
    foam.foam = PracticeBall()
    XCTAssertThrowsError(try PortraitGeometry(foam))
    XCTAssertNotNil(PortraitClubSelection("4 hybrid").problem(foam: true))
    XCTAssertEqual(try PortraitGeometry(clip(tee: 10)).teeMM, 10)
    XCTAssertEqual(PortraitGeometry.clubKey("GW 50°"), "GW")
    XCTAssertNil(PortraitGeometry.clubKey("GW 52°"))
    var changed = try clip()
    changed.mountChanged = true
    XCTAssertThrowsError(try PortraitGeometry(changed))
  }

  func testImpactSearchRejectsWagglesAndSamplingGaps() throws {
    let ball = [UInt8](repeating: 220, count: 144)
    let mat = [UInt8](repeating: 38, count: 144)
    var images = [PortraitMovie.Patch](repeating: ball, count: 100)
    images[20] = mat
    XCTAssertEqual(PortraitMovie.departures(images), [])
    images[44] = [UInt8](repeating: 0, count: 144)
    for i in 50..<100 { images[i] = mat }
    let center = try XCTUnwrap(PortraitMovie.departures(images).first)
    XCTAssertLessThanOrEqual(abs(center - 50), 1)
    var times = (0..<100).map { Double($0) / 240 }
    XCTAssertEqual(try PortraitMovie.window(at: 50, times: times), 44..<60)
    times.remove(at: 53)
    XCTAssertThrowsError(try PortraitMovie.window(at: 50, times: times))
    XCTAssertThrowsError(try PortraitMovie.window(at: 3, times: times))
    XCTAssertThrowsError(try PortraitMovie.window(at: 98, times: times))
  }

  func testAutomaticDepartureSearchRanksWithinTheLockedInterval() throws {
    var images = [PortraitMovie.Patch]()
    // Several much stronger patch changes are unrelated to this trigger.
    for level: UInt8 in [220, 15, 225, 30, 48] {
      images += Array(repeating: [UInt8](repeating: level, count: 40), count: 44)
    }
    let eligible = Set(170...181)
    XCTAssertFalse(PortraitMovie.departures(images).contains(where: eligible.contains))
    let centers = PortraitMovie.departures(images, near: eligible)
    XCTAssertEqual(centers.count, 1)
    XCTAssertLessThanOrEqual(abs(try XCTUnwrap(centers.first) - 176), 1)
    XCTAssertTrue(PortraitMovie.departures(images, near: Set(150...158)).isEmpty)
    XCTAssertTrue(PortraitMovie.departures(images, near: []).isEmpty)
  }

  func testLongOrDisputedContactTimingStaysOutOfScoring() {
    XCTAssertTrue(PortraitAnalysis.requiresTimingReview(hint: 1, frameTime: 1, prolonged: true))
    for sign in [-1.0, 1.0] {
      XCTAssertFalse(PortraitAnalysis.requiresTimingReview(
        hint: 1, frameTime: 1 + sign / 240, prolonged: false))
      XCTAssertTrue(PortraitAnalysis.requiresTimingReview(
        hint: 1, frameTime: 1 + sign * 2 / 240, prolonged: false))
    }
  }

  func testOutgoingEvidenceLocatesAHiddenDepartureBeforeSelectingTheBurst() {
    let images = Array(repeating: [UInt8](repeating: 70, count: 464 * 192), count: 44)
    var rows = Array(repeating: [[Double]](), count: images.count)
    func proposed() -> Int? {
      let times = images.indices.map { Double($0) / 240 }
      guard let track = PortraitSolver.outwardTrack(
        frames: images, candidates: rows, address: SIMD2(200, 150), diameter: 10),
        let estimate = PortraitContact.flight(
          track: track, times: times, address: Pixel(200, 150), diameter: 10,
          offset: 0, scan: 0, range: 2.5)
      else { return nil }
      return Int((estimate.seconds * 240).rounded())
    }
    // No visible ball in the address patch for most of the interval.
    // A highlight and two outward samples cannot establish a trajectory.
    rows[7] = [[220, 140, 10, 0.90]]
    rows[28] = [[200, 130, 10, 0.90]]
    rows[29] = [[200, 120, 10, 0.90]]
    XCTAssertNil(proposed())
    rows[30] = [[200, 110, 10, 0.90]]
    XCTAssertEqual(proposed(), 26)
    // A near-stationary reflection scores on many more frames than the
    // rapidly departing ball. Its total movement is under one diameter.
    for i in 6...20 {
      rows[i] = [[216 + 0.5 * Double(i - 6), 150, 10, 0.99]]
    }
    XCTAssertEqual(proposed(), 26)
    // Do not extrapolate an object that first appears far from the tee.
    for i in 28...30 { rows[i][0][1] -= 50 }
    XCTAssertNil(proposed())
    for i in 28...30 { rows[i][0][1] += 50 }
    // A confirmed return makes the whole window ineligible.
    for i in 40...43 { rows[i] = [[200, 150, 10, 0.98]] }
    XCTAssertNil(proposed())
  }

  func testContactUsesFrameClockSensorRowAndPerspective() throws {
    let address = Pixel(100, 160)
    let scan = 0.004
    let times = (0..<16).map { 0.1 + Double($0) / 240 }
    let shift = scan * (0.5 - 100.5 / 540)
    let expected = times[6] + shift - 0.5 / 240
    // A trajectory moving away in depth. The first observation is
    // 4.5 frames late and the projected speed is no longer constant.
    var track = [[Double]]()
    for i in 10...15 {
      let dt = Double(i) - 5.5
      let radius = 20 * dt / (1 + 0.03 * dt)
      track.append([Double(i), 100, 160 - radius, 10 / (1 + 0.03 * dt), 0.9])
    }
    func estimate(_ t: [Double]) -> PortraitContact.Flight? {
      PortraitContact.flight(track: track, times: t, address: address, diameter: 10,
        offset: 0, scan: scan, range: 2.5)
    }
    let late = try XCTUnwrap(estimate(times))
    XCTAssertEqual(late.seconds, expected, accuracy: 0.2 / 240)
    XCTAssertEqual(late.observations, 6)
    let clock = PortraitContact.combine(late, club: nil, hint: nil, soundDelta: nil, range: 2.5)
    XCTAssertTrue(clock.needsReview(at: expected))
    var corrupt = times
    corrupt[13] = times[12]
    XCTAssertNil(estimate(corrupt))
    track.removeLast(3)
    XCTAssertNil(estimate(times))
    track[0][1] = .nan
    XCTAssertNil(estimate(times))
  }

  func testPreImpactArcMustActuallyApproachTheRestingBall() throws {
    let times = (0..<16).map { 1 + Double($0) / 240 }
    func estimate(_ points: [Pixel]) -> Double? {
      PortraitContact.approach(.init(points: points, rmsPixels: 0), times: times,
        address: Pixel(200, 140), diameter: 10, offset: 0, scan: 0)
    }
    let approach = (0..<5).map { Pixel(200, 170 - 5 * Double($0)) }
    XCTAssertEqual(try XCTUnwrap(estimate(approach)), times[6], accuracy: 0.05 / 240)
    XCTAssertNil(estimate(approach.reversed()))
    XCTAssertNil(estimate(approach.map { Pixel(220, $0.y) }))
    XCTAssertNil(estimate(Array(repeating: approach[0], count: 5)))
  }

  func testOnlyAnIsolatedPeakInTheCoverWindowIsEligible() throws {
    XCTAssertEqual(try XCTUnwrap(PortraitMonitor.soundDelta(
      [0.2, 0.91], hint: 1, cover: 0.1)), -0.09, accuracy: 0.00001)
    XCTAssertNil(PortraitMonitor.soundDelta([0.91], hint: 1, cover: 0))
    XCTAssertNil(PortraitMonitor.soundDelta([0.8, 1.01], hint: 1, cover: 0.3))
    XCTAssertNil(PortraitMonitor.soundDelta([.nan, 1.2], hint: 1, cover: 0.1))
  }

  func testAudioTravelDelayFusionAndTimingDisagreement() throws {
    let ball = PortraitContact.Flight(seconds: 1, uncertainty: 0.5 / 240, observations: 5,
      hiddenFrames: 1, medianErrorPixels: 0.3)
    func combine(club: Double?, audio: Double?) -> PortraitContact {
      PortraitContact.combine(ball, club: club, hint: 1.02, soundDelta: audio, range: 3.43)
    }
    let joined = combine(club: 1.002, audio: -0.01)
    XCTAssertEqual(try XCTUnwrap(joined.soundSeconds), 1, accuracy: 0.00001)
    XCTAssertGreaterThan(try XCTUnwrap(joined.seconds), 1)
    XCTAssertLessThan(try XCTUnwrap(joined.seconds), 1.002)
    XCTAssertFalse(joined.needsReview(at: 1))
    XCTAssertTrue(joined.needsReview(at: 1 + 1.0 / 240, hint: 1 + 2.0 / 240))
    XCTAssertTrue(combine(club: 1.006, audio: -0.016).conflict)
    XCTAssertEqual(combine(club: nil, audio: nil).seconds, 1)
    XCTAssertTrue(combine(club: 1.03, audio: -0.01).conflict)
    let disputed = combine(club: 1, audio: 0.02)
    XCTAssertTrue(disputed.conflict)
    XCTAssertNil(disputed.seconds)
    XCTAssertTrue(disputed.needsReview(at: 1))
    let data = try JSONEncoder().encode(disputed)
    XCTAssertTrue(try JSONDecoder().decode(PortraitContact.self, from: data).conflict)
  }

  func testAutoBallReferenceIgnoresIsolatedClubheadDuringFirstFrame() throws {
    let origin = SIMD2<Double>(195, 120)
    var rows = Array(repeating: [[Double]](), count: 16)
    rows[0] = [[199, 122, 11, 0.98]]
    XCTAssertNil(PortraitAnalysis.confirmedAddress(rows, near: origin))
    for n in 1...4 { rows[n] = [[195.5, 119.5, 10, 0.95]] }
    XCTAssertEqual(PortraitAnalysis.confirmedAddress(rows, near: origin), [195.5, 119.5])
    rows[1] = []
    XCTAssertNil(PortraitAnalysis.confirmedAddress(rows, near: origin))
  }

  func testFoamWindowAllowsOneShortGapOnlyAfterDeparture() throws {
    let original = (0..<50).map { Double($0) * 0.004175 }
    for lost in 1...3 {
      var times = original
      times.removeSubrange(24..<(24 + lost))
      XCTAssertThrowsError(try PortraitMovie.window(at: 20, times: times))
      XCTAssertEqual(try PortraitMovie.window(at: 20, times: times, foam: true), 14..<30)
    }
    for missing in [[17], [20], [22], [24, 25, 26, 27], [23, 26]] {
      var times = original
      for i in missing.reversed() { times.remove(at: i) }
      XCTAssertThrowsError(try PortraitMovie.window(at: 20, times: times, foam: true))
    }
    for shift in [-1.0, -0.3, 0.25, 1.4, Double.nan] {
      var times = original
      for i in 24..<times.count { times[i] += shift / 240 }
      XCTAssertThrowsError(try PortraitMovie.window(at: 20, times: times, foam: true))
    }
  }

  func testFoamPathUsesElapsedTicksButSavesMovieIndices() throws {
    let pixels = [UInt8](repeating: 70, count: 464 * 192)
    let frames = Array(repeating: pixels, count: 16)
    var candidates = Array(repeating: [[Double]](), count: 16)
    var times = (0..<50).map { Double($0) / 240 }
    times.removeSubrange(24...26)
    let range = try PortraitMovie.window(at: 20, times: times, foam: true)
    // Four ticks elapsed between neighboring movie samples 9 and 10.
    for i in 6...12 {
      let elapsed = Double(i - 5 + (i >= 10 ? 3 : 0))
      candidates[i] = [[210, 151 - 14 * elapsed, 10, 0.95]]
    }
    let path = try XCTUnwrap(PortraitSolver.ballTrack(
      frames: frames, candidates: candidates, address: [210, 151], diameter: 10, times: times[range]))
    XCTAssertEqual(path.map { Int($0[0]) }, Array(6...12))
    guard path.count == 7 else { return }
    XCTAssertEqual(path[4][2], 39)
    XCTAssertEqual(times[range.lowerBound + Int(path[4][0])], 27.0 / 240, accuracy: 1e-8)
  }

  func testGapDoesNotExtendTheTimeToAcquireTheBall() throws {
    let frames = Array(repeating: [UInt8](repeating: 70, count: 464 * 192), count: 16)
    var rows = Array(repeating: [[Double]](), count: 16)
    for i in 9...15 { rows[i] = [[210, 120 - 10 * Double(i - 9), 10, 0.95]] }
    var times = (0..<50).map { Double($0) / 240 }
    times.removeSubrange(23...25)
    let range = try PortraitMovie.window(at: 20, times: times, foam: true)
    XCTAssertNotNil(PortraitSolver.ballTrack(
      frames: frames, candidates: rows, address: [210, 151], diameter: 10))
    XCTAssertNil(PortraitSolver.ballTrack(
      frames: frames, candidates: rows, address: [210, 151], diameter: 10, times: times[range]))
  }

  func testRestingBallRequiresConsistentPreImpactDetections() {
    let near = SIMD2<Double>(200, 120)
    var rows = Array(repeating: [[204.0, 118.0, 11.0, 0.9, 0.1, 0.2, 0.3]], count: 16)
    rows[0] = [[199, 120, 11, 0.9]]
    let rest = PortraitSolver.restingBall(rows, near: near)
    XCTAssertTrue(rest.stable)
    XCTAssertEqual(rest.center, SIMD2<Double>(204, 118))
    rows[1][0][3] = 0.2
    XCTAssertFalse(PortraitSolver.restingBall(rows, near: near).stable)
    XCTAssertFalse(PortraitSolver.restingBall(rows, near: .zero).stable)
  }

  func testFoamDepartureAtEqualBrightnessRejectsAQuickReturn() throws {
    let mat = [UInt8](repeating: 128, count: 144)
    let ball = [UInt8](repeating: 205, count: 144)
    let y = Array(repeating: mat, count: 90)
    var cr = Array(repeating: ball, count: 90)
    cr[14] = mat
    XCTAssertTrue(PortraitMovie.departures(y, cr: cr).isEmpty)
    for i in 48..<90 { cr[i] = mat }
    XCTAssertTrue(PortraitMovie.departures(y).isEmpty)
    let departure = try XCTUnwrap(PortraitMovie.departures(y, cr: cr).first)
    XCTAssertLessThanOrEqual(abs(departure - 48), 1)
    XCTAssertEqual(PortraitMovie.departures(y, cb: cr), [departure])
    cr.removeLast()
    XCTAssertTrue(PortraitMovie.departures(y, cr: cr).isEmpty)
  }

  private func foamFrames(_ paint: SIMD3<UInt8>, moving: Bool = true) -> PortraitMovie.Frames {
    var frames = PortraitMovie.Frames()
    for i in 0..<16 {
      var y = [UInt8](repeating: 120, count: 464 * 192)
      var b = [UInt8](repeating: 128, count: y.count)
      var r = b
      let v = 124 - (moving ? 11 * max(0, i - 6) : 0)
      for dy in -5...5 {
        for dx in -5...5 where dx * dx + dy * dy <= 25 {
          let k = (v + dy) * 464 + 210 + dx
          y[k] = paint.x
          b[k] = paint.y
          r[k] = paint.z
        }
      }
      frames.luma.append(y)
      frames.cb.append(b)
      frames.cr.append(r)
    }
    return frames
  }

  func testFoamContrastUsesAddressColorAcrossTheBurst() throws {
    let address = [210.0, 124.0]
    let neutral = foamFrames([120, 128, 128])
    XCTAssertNil(neutral.foamContrast(address: address, diameter: 10))
    let bright = foamFrames([230, 128, 128])
    XCTAssertNil(bright.foamContrast(address: address, diameter: 10))
    let paints: [SIMD3<UInt8>] = [[120, 94, 205], [120, 200, 115], [25, 128, 128]]
    for paint in paints {
      let clip = foamFrames(paint)
      let frames = try XCTUnwrap(clip.foamContrast(address: address, diameter: 10))
      let rest = 124 * 464 + 210, flight = 80 * 464 + 210
      XCTAssertGreaterThan(frames[0][rest], frames[0][flight])
      XCTAssertGreaterThan(frames[10][flight], frames[10][rest])
    }
  }

  func testFoamContrastFeedsExistingDetectorAndRejectsStationaryBall() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let detector = try PortraitDetector()
    let address = [210.0, 124.0]
    func track(_ burst: PortraitMovie.Frames) throws -> [[Double]]? {
      let frames = try XCTUnwrap(burst.foamContrast(address: address, diameter: 10))
      return try PortraitSolver.ballTrack(
        frames: frames, candidates: detector.candidates(frames), address: address, diameter: 10)
    }
    XCTAssertNil(try track(foamFrames([120, 94, 205], moving: false)))
    let moving = try XCTUnwrap(track(foamFrames([120, 94, 205])))
    XCTAssertGreaterThanOrEqual(moving.count, 5)
    for row in moving {
      XCTAssertEqual(row[1], 210, accuracy: 2)
      XCTAssertEqual(row[2], 124 - (row[0] - 6) * 11, accuracy: 2)
    }
  }

  func testBadLaunchDoesNotProduceAProjection() throws {
    XCTAssertNil(try PortraitAnalysis.project([1, 2]))
    XCTAssertNil(try PortraitAnalysis.project([Double](repeating: -1, count: 12)))
  }

  @MainActor func testShotLabSavesWithoutGameAndResumesAfterANoRead() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let setup = try clip()
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let play = PortraitPlay(map: .shotLab)
    XCTAssertEqual(play.mode, .shotLab)
    XCTAssertFalse(play.mode.rendersGame)
    try play.start(setup, recorder: recorder)
    let round = try XCTUnwrap(play.session.round)
    var folders = [URL]()
    defer {
      play.pause(recorder)
      for folder in folders { try? FileManager.default.removeItem(at: folder) }
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    func recording(_ sequence: Int, reviewOnly: Bool? = nil) throws -> FullSwingClip {
      var take = try clip()
      take.automatic = .init(session: round.id, sequence: sequence, detectedAt: Date(), reviewOnly: reviewOnly)
      take.clock = try FullSwingClock(times: (0..<60).map { Double($0) / 240 }, requestedFPS: 240)
      try FileManager.default.createDirectory(at: take.folder, withIntermediateDirectories: true)
      folders.append(take.folder)
      try take.write()
      try Data().write(to: take.movie)
      return take
    }
    XCTAssertTrue(play.canPlay)
    XCTAssertFalse(play.pending)
    let first = try recording(1)
    play.receive(.armed)
    play.receive(.checking)
    play.receive(.departure(first.id))
    XCTAssertEqual(play.reservation, first.id)
    XCTAssertFalse(play.canPlay)
    play.receive(.saved(first))
    let hidden = try recording(2, reviewOnly: true)
    play.receive(.review(hidden.id))
    play.receive(.saved(hidden))
    XCTAssertEqual(play.reservation, first.id)
    XCTAssertEqual(play.latest?.id, first.id)
    XCTAssertNil(play.missedID)
    let flight = try XCTUnwrap(RegulationFlight.flight(
      .init(mph: 107, elevation: 18, direction: 2, rpm: 5800, axis: -3), optical: false))
    var result = PortraitAnalysis(
      clipID: first.id, model: PortraitAnalysis.version, frame: 29, manual: false,
      addressRefined: false, values: [107, 18, 2, 78, 24, 1, 1.5, -2, 0, 0, 5800, -3],
      track: [[7, 220, 120, 10, 1], [8, 221, 90, 10, 1], [9, 222, 63, 10, 1]],
      optical: nil, flight: flight)
    result.strike = BehindStrike(motion: .swing,
      contact: .init(atMarker: 0.94, nextFrame: 0.93, threshold: 0.9), outgoing: true)
    play.analyzed(first, .success(result))
    let saved = try XCTUnwrap(play.displayedLabShot)
    folders.append(saved.folder)
    XCTAssertEqual(saved.id, first.id)
    XCTAssertEqual(saved.mapID, GameMap.shotLab.id)
    XCTAssertNil(saved.game)
    XCTAssertNil(play.flightID)
    XCTAssertTrue(play.canPlay)
    play.reviewing = true
    XCTAssertFalse(play.canPlay)
    play.reviewing = false
    play.recheckBall(recorder)
    let missed = try recording(3)
    play.receive(.armed)
    play.receive(.departure(missed.id))
    XCTAssertNil(play.displayedLabShot)
    play.receive(.saved(missed))
    play.analyzed(missed, .failure(Issue("No flight")))
    play.analyzed(first, .success(result))  // A late callback cannot replace the no-read.
    let obscured = try recording(4, reviewOnly: true)
    play.receive(.review(obscured.id))
    play.receive(.saved(obscured))
    XCTAssertEqual(play.missedID, missed.id)
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.reads, 1)
    play.pause(recorder)

    let resumed = PortraitPlay(resume: round)
    try resumed.start(setup, recorder: recorder)
    defer { resumed.pause(recorder) }
    XCTAssertEqual(resumed.count, 4)
    XCTAssertEqual(resumed.lastReview?.id, obscured.id)
    XCTAssertEqual(resumed.reads, 1)
    XCTAssertEqual(resumed.latestLabShot?.id, first.id)
    XCTAssertEqual(resumed.missedID, missed.id)
    XCTAssertEqual(resumed.latest?.id, missed.id)
    XCTAssertNil(resumed.displayedLabShot)
    XCTAssertTrue(resumed.canPlay)
  }

  @MainActor func testBehindPredictionDoesNotOverrideLaunchChecks() throws {
    var take = try clip()
    take.automatic = .init(session: UUID(), sequence: 1, detectedAt: Date(),
      offsetSeconds: 30.0 / 240, ballRaw: take.alignment?.ballRaw)
    take.clock = try FullSwingClock(times: (0..<60).map { Double($0) / 240 }, requestedFPS: 240)
    let flight = try XCTUnwrap(RegulationFlight.flight(
      .init(mph: 107, elevation: 18, direction: 2, rpm: 5800, axis: -3), optical: false))
    var result = PortraitAnalysis(clipID: take.id, model: PortraitAnalysis.version, frame: 30,
      manual: false, addressRefined: false, values: [107, 18, 2, 78, 24, 1, 1.5, -2, 0, 0, 5800, -3],
      track: [[7, 216, 122, 10, 1], [8, 217, 91, 10, 1], [9, 218, 64, 10, 1]],
      optical: nil, flight: flight)
    let contact = BehindContact.Evidence(atMarker: 0.99, nextFrame: 0.99, threshold: 0.9)
    result.strike = BehindStrike(motion: .swing, contact: contact, outgoing: false, video: .likelyHit)
    XCTAssertTrue(BehindStrike.applies(to: take))
    XCTAssertFalse(result.permitsStrike(for: take))
    XCTAssertNil(result.projection)
    let play = PortraitPlay(map: nil)
    play.receive(.departure(take.id))
    play.receive(.saved(take))
    play.analyzed(take, .success(result))
    XCTAssertEqual(play.missedID, take.id)
    XCTAssertEqual(play.reads, 0)
    XCTAssertNil(play.reading)
    result.strike = BehindStrike(motion: .swing, contact: contact, outgoing: true, video: .unlikelyHit)
    XCTAssertTrue(result.permitsStrike(for: take))
    XCTAssertNotNil(result.projection)
    result.timingUncertain = true
    result.strike?.video = .likelyHit
    XCTAssertNil(result.projection)
    XCTAssertNil(ImpactReading.portrait(result, club: take.club))
  }

  @MainActor func testBehindStrikeVetoKeepsGameWatchAndReview() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    recorder.club = "7 iron"
    let play = PortraitPlay()
    var take = try clip()
    try play.start(take, recorder: recorder)
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    let impact = 30.0 / 240
    take.automatic = .init(session: round.id, sequence: 1, detectedAt: Date(),
      offsetSeconds: impact, ballRaw: take.alignment?.ballRaw)
    take.clock = try FullSwingClock(times: (0..<60).map { Double($0) / 240 }, requestedFPS: 240)
    XCTAssertTrue(BehindStrike.applies(to: take))
    let flight = try XCTUnwrap(RegulationFlight.flight(
      .init(mph: 107, elevation: 18, direction: 2, rpm: 5800, axis: -3), optical: false))
    var result = PortraitAnalysis(clipID: take.id, model: PortraitAnalysis.version, frame: 30,
      manual: false, addressRefined: false, values: [107, 18, 2, 78, 24, 1, 1.5, -2, 0, 0, 5800, -3],
      track: [[7, 216, 122, 10, 1], [8, 217, 91, 10, 1], [9, 218, 64, 10, 1]],
      optical: nil, flight: flight)
    let archived = try JSONDecoder().decode(PortraitAnalysis.self, from: JSONEncoder().encode(result))
    XCTAssertNil(archived.strike)
    XCTAssertNotNil(archived.projection)
    let pass = BehindContact.Evidence(atMarker: 0.99, nextFrame: 0.99, threshold: 0.9)
    result.strike = BehindStrike(motion: .unknown, contact: pass, outgoing: true)
    let pending = try JSONDecoder().decode(PortraitAnalysis.self, from: JSONEncoder().encode(result))
    XCTAssertEqual(pending.strike, result.strike)
    XCTAssertNil(pending.projection)
    XCTAssertNil(ImpactReading.portrait(pending, club: take.club))
    XCTAssertThrowsError(try PortraitPlay.saveShot(take, pending, in: play.session))
    var calls = 0
    play.watch { _, _ in calls += 1 }
    play.receive(.armed)
    play.receive(.departure(take.id))
    play.receive(.saved(take))
    XCTAssertEqual(play.reservation, take.id)
    play.analyzed(take, .success(pending))
    XCTAssertNil(play.reservation)
    XCTAssertEqual(play.missedID, take.id)
    XCTAssertEqual(play.reads, 0)
    XCTAssertTrue(play.canPlay)
    XCTAssertTrue(play.feedback.contains("No score"))
    XCTAssertEqual(calls, 0)
    XCTAssertTrue(play.session.currentShots.isEmpty)
    result.strike = BehindStrike(motion: .swing, contact: pass, outgoing: true)
    XCTAssertNotNil(result.projection)
    result.timingUncertain = true
    XCTAssertNil(result.projection)
    XCTAssertNil(ImpactReading.portrait(result, club: take.club))
    take.automatic = nil
    XCTAssertFalse(BehindStrike.applies(to: take))
  }

  @MainActor func testAutoGameReservesOnlyAnAwaitedSwingAndRetriesNoReads() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    recorder.club = "7 iron"
    let play = PortraitPlay()
    let take = try clip()
    try play.start(take, recorder: recorder)
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    XCTAssertTrue(round.portrait == true)
    XCTAssertFalse(play.canPlay)
    play.receive(.departure(take.id))
    var callbacks = 0
    play.watch { data, error in
      callbacks += 1
      XCTAssertTrue(data is NSNull)
      XCTAssertNil(error)
    }
    XCTAssertNil(play.reservation)
    play.receive(.saved(take))
    XCTAssertEqual(play.count, 1)
    XCTAssertTrue(play.canPlay)
    let next = try clip()
    play.receive(.armed)
    XCTAssertEqual(play.message, "Ready to swing")
    play.receive(.departure(next.id))
    XCTAssertEqual(play.reservation, next.id)
    XCTAssertFalse(play.canPlay)
    play.receive(.saved(next))
    play.analyzed(next, .failure(Issue("Unclear track.")))
    XCTAssertNil(play.reservation)
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.count, 2)
    XCTAssertEqual(play.reads, 0)
    XCTAssertEqual(callbacks, 0)
    let missed = UUID()
    play.receive(.departure(missed))
    play.receive(.failed(missed, "disk full"))
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.count, 2)
    XCTAssertEqual(play.saving, 0)
    XCTAssertEqual(callbacks, 0)
    play.changeClub("8 iron", recorder: recorder)
    XCTAssertEqual(recorder.club, "8 iron")
    XCTAssertTrue(play.active)
    recorder.marks = [Pixel(0.4, 0.8), Pixel(0.4, 0.5)]
    play.changeClub("Driver", recorder: recorder)
    XCTAssertEqual(recorder.club, "Driver")
    XCTAssertEqual(recorder.teeMM, 35)
    XCTAssertTrue(recorder.marks.isEmpty)
    XCTAssertEqual(play.session.round?.id, round.id)
    XCTAssertEqual(callbacks, 1)
    XCTAssertFalse(play.pending)
    XCTAssertFalse(play.active)
    XCTAssertEqual(PortraitPlay(resume: round).session.round?.id, round.id)
  }

  @MainActor func testDelayedFoamCandidateCannotConsumeANewerWatch() throws {
    guard PortraitAnalysis.available, ClubLab.available else {
      throw XCTSkip("Optional portrait or club weights absent.")
    }
    let play = PortraitPlay()
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    var take = try clip()
    take.foam = PracticeBall(grams: 7)
    try play.start(take, recorder: recorder)
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    XCTAssertTrue(recorder.useFoam)
    XCTAssertFalse(play.changeClub("4 hybrid", recorder: recorder))
    XCTAssertEqual(recorder.club, take.club)
    play.receive(.armed)
    play.receive(.checking)
    play.watch { _, _ in }
    play.receive(.departure(take.id))
    XCTAssertNil(play.reservation)
    play.receive(.saved(take))
    play.receive(.lowContrast)
    XCTAssertTrue(play.message.contains("Low ball contrast"))
    play.receive(.armed)
    play.receive(.checking)
    XCTAssertNil(play.reservation)
    let next = UUID()
    play.receive(.departure(next))
    XCTAssertEqual(play.reservation, next)
  }

  @MainActor func testZoneChangesClubWithoutRestartingOrDisplayingThePreviousReading() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let suite = "behind-switch-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let recorder = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults)
    let play = PortraitPlay()
    let take = try clip()
    let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304)
    XCTAssertThrowsError(
      try play.start(clip(club: "Driver", tee: 103), recorder: recorder, zone: zone))
    XCTAssertThrowsError(try play.start(clip(club: "unlisted"), recorder: recorder, zone: zone))
    try play.start(take, recorder: recorder, zone: zone)
    let round = try XCTUnwrap(play.session.round)
    defer {
      play.pause(recorder)
      try? FileManager.default.removeItem(
        at: RoundRecord.directory.appendingPathComponent(round.id.uuidString + ".json"))
    }
    XCTAssertTrue(play.canChangeClub)
    XCTAssertFalse(play.canPlay)
    play.receive(.armed)
    XCTAssertTrue(play.changeClub(take.club, recorder: recorder))
    XCTAssertTrue(play.armed)
    play.receive(.checking)
    XCTAssertFalse(play.changeClub("Driver", recorder: recorder))
    play.receive(.departure(take.id))
    XCTAssertFalse(play.changeClub("Driver", recorder: recorder))
    XCTAssertEqual(recorder.club, "7 iron")
    play.receive(.saved(take))
    XCTAssertEqual(play.latest?.id, take.id)
    play.watch { _, _ in }
    play.receive(.armed)
    XCTAssertTrue(play.changeClub("Driver", recorder: recorder))
    XCTAssertEqual(recorder.club, "Driver")
    XCTAssertEqual(recorder.teeMM, 35)
    XCTAssertFalse(play.armed)
    XCTAssertNil(play.latest)
    play.analyzed(take, .failure(Issue("Late analysis")))
    XCTAssertTrue(play.feedback.isEmpty)
    XCTAssertTrue(play.changeClub("4 hybrid", recorder: recorder))
    XCTAssertEqual(recorder.club, "4 hybrid")
    XCTAssertTrue(recorder.selection.launchOnly)
    XCTAssertTrue(play.changeClub("SW 56°", recorder: recorder))
    XCTAssertEqual(recorder.club, "SW 56°")
    XCTAssertEqual(recorder.teeMM, 0)
    XCTAssertTrue(play.active)
    XCTAssertTrue(play.canPlay)
    XCTAssertEqual(play.session.round?.id, round.id)
    XCTAssertEqual(play.count, 1)
    play.receive(.armed)
    let next = try clip(club: "SW 56°")
    play.receive(.departure(next.id))
    play.receive(.saved(next))
    XCTAssertFalse(play.changeClub("Driver", recorder: recorder))
    XCTAssertEqual(recorder.club, "SW 56°")
    XCTAssertEqual(play.reservation, next.id)
  }

  #if targetEnvironment(simulator)
    // Opt in with a manifest in the simulator's Documents folder. Only read
    // the listed guest clips. Never replace their saved results or sidecars.
    func testOptionalBehindReviewReplay() async throws {
      let manifest = URL.documentsDirectory.appending(path: "BehindReplay.json")
      guard FileManager.default.fileExists(atPath: manifest.path) else {
        throw XCTSkip("No optional Behind replay manifest.")
      }
      enum Outcome: String, Decodable { case flight, review, absent, frameGap }
      struct Example: Decodable {
        let id: UUID
        let expected: Outcome
        let contactSeconds: Double?
        let sizeMismatch: Bool?
        let confirmedStrike: Bool?
      }
      let examples = try JSONDecoder().decode([Example].self, from: Data(contentsOf: manifest))
      XCTAssertFalse(examples.isEmpty)
      let clips = FullSwingClip.recent()
      for (index, example) in examples.enumerated() {
        let clip = try XCTUnwrap(clips.first { $0.id == example.id })
        var fit: PortraitAnalysis?
        do {
          let result = try await PortraitAnalysis.analyze(clip, rtx: true)
          fit = result
          print("Behind replay", index + 1, "frame", result.frame, "observations", result.track.count)
          XCTAssertFalse(result.manual)
          switch example.expected {
          case .absent, .frameGap: XCTFail("Unexpected reading for clip \(index + 1)")
          case .flight: XCTAssertNotNil(result.projection)
          case .review:
            XCTAssertTrue(result.timingUncertain == true)
            XCTAssertNil(result.projection)
            XCTAssertNil(result.flight)
            XCTAssertFalse(result.hasLaunchFit)
            XCTAssertNil(result.rtx)
          }
          if let expected = example.sizeMismatch {
            XCTAssertEqual(result.ballSizeMismatch(clip), expected, "Clip \(index + 1)")
          }
          if let seconds = example.contactSeconds {
            let fit = try XCTUnwrap(result.contact)
            XCTAssertGreaterThanOrEqual(fit.ball.observations, 4)
            XCTAssertEqual(try XCTUnwrap(fit.seconds), seconds, accuracy: 1.5 / 240)
          }
        } catch let error as Issue where example.expected == .frameGap {
          XCTAssertTrue(error.message.hasPrefix("Missing or irregular frames near impact"), error.message)
          print("Behind replay", index + 1, "frame gap")
        } catch let error as Issue where example.expected == .absent {
          XCTAssertTrue(error.message.hasPrefix("No clear flight"), error.message)
          print("Behind replay", index + 1, "no flight")
        }
        if let expected = example.confirmedStrike {
          XCTAssertTrue(BehindStrike.applies(to: clip))
          let directory = try XCTUnwrap(RTXPack.directory)
          let strike = await BehindStrike.check(clip, fit: fit, directory: directory)
          XCTAssertEqual(strike.supported, expected, "Clip \(index + 1) · \(strike.summary)")
          if var fit {
            fit.strike = strike
            XCTAssertEqual(fit.permitsStrike(for: clip), expected)
            if !expected || fit.timingUncertain == true { XCTAssertNil(fit.projection) }
          }
        }
      }
    }

    func testOptionalSyntheticMovies() async throws {
      let fixtures = FullSwingClip.recent().filter {
        $0.capture.camera == "Synthetic preview" && $0.automatic == nil
      }
      guard !fixtures.isEmpty && PortraitAnalysis.available else {
        throw XCTSkip("Optional private portrait movies and model assets not provisioned.")
      }
      for clip in fixtures {
        let result = try await PortraitAnalysis.analyze(clip)
        XCTAssertLessThanOrEqual(abs(result.frame - 480), 2)
        XCTAssertEqual(result.values.count, 12)
        XCTAssertNotNil(result.flight)
        XCTAssertFalse(result.manual)
        let manual = try await PortraitAnalysis.analyze(clip, at: result.frame)
        XCTAssertTrue(manual.manual)
        XCTAssertEqual(manual.values[0], result.values[0], accuracy: 0.01)
      }
    }
  #endif
}

extension PortraitAnalysisTests {
  func testZoneFloorLineUsesBothTapsOnceAndIgnoresSyntheticTargets() throws {
    let pitch = 12.0 * Double.pi / 180
    let up = V3(-cos(pitch), 0, -sin(pitch))
    let height = 1.15
    // Project a ground line offset from the ball, independent of the solver.
    func raw(_ depth: Double, _ lateral: Double, level: Double = 0) -> Pixel {
      let drop = height - level
      let scale = 680 / (depth * cos(pitch) + drop * sin(pitch))
      return Pixel(
        479.5 + scale * (drop * cos(pitch) - depth * sin(pitch)), 269.5 - scale * lateral)
    }
    let ball = raw(3.1, 0.18, level: radius + 0.035)
    let oldJSON = Data(#"{"minX":535,"maxX":770,"minY":150,"maxY":300}"#.utf8)
    let legacy = try JSONDecoder().decode(PortraitZone.self, from: oldJSON)
    XCTAssertNil(legacy.targetLine)
    XCTAssertFalse(
      String(decoding: try JSONEncoder().encode(legacy), as: UTF8.self).contains("targetLine"))
    for degrees in [-6.0, 7.0] {
      let yaw = degrees * Double.pi / 180
      let line = PortraitTargetLine(
        nearRaw: raw(2.1, -0.24), farRaw: raw(2.1 + 1.5 * cos(yaw), -0.24 + 1.5 * sin(yaw)))
      var zone = legacy
      zone.targetLine = line
      let fix = try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: 115, teeMM: 35, targetLine: line)
      let projected = raw(3.1 + 1.5 * cos(yaw), 0.18 + 1.5 * sin(yaw))
      XCTAssertEqual(fix.targetRaw.distance(projected), 0, accuracy: 1e-7)
      var take = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: "Driver", mount: .portrait,
        capture: try clip().capture, viewpoint: .trailArm, lensCM: 115, teeMM: 35,
        alignment: fix, focalPixels: 1360, upRaw: [up.x, up.y, up.z],
        configuredReadoutSeconds: 0.002)
      take.automatic = .init(
        session: UUID(), sequence: 1, detectedAt: Date(), ballRaw: ball, zone: zone)
      let copy = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(take))
      XCTAssertEqual(copy.automatic?.zone?.targetLine, line)
      let g = try PortraitGeometry(copy)
      XCTAssertEqual(g.matrix[0][0], sin(yaw), accuracy: 1e-7)
      XCTAssertEqual(g.matrix[0][1], cos(yaw), accuracy: 1e-7)
      // Replaying the same saved second point without taps must give camera aim.
      take.automatic?.zone = legacy
      XCTAssertEqual(try PortraitGeometry(take).matrix[0][0], 0, accuracy: 1e-7)
      take.automatic?.zone?.targetLine = .init(nearRaw: line.farRaw, farRaw: line.nearRaw)
      XCTAssertThrowsError(try PortraitGeometry(take))
    }
  }

  func testZoneRejectsInvalidFloorLines() {
    let near = Pixel(720, 240)
    for far in [
      near, Pixel(715, 244), Pixel(410, 200), Pixel(620, -1), Pixel(.nan, 200), Pixel(820, 240),
    ] {
      let line = PortraitTargetLine(nearRaw: near, farRaw: far)
      XCTAssertThrowsError(
        try PortraitGeometry.zoneForward(
          line, up: V3(-1, 0, 0), focal: 680, lensCM: 90))
    }
  }

  func testZoneUsesDetectedCenterAndCameraHeadingAwayFromStation() throws {
    for (degrees, tee) in [(12.0, 35), (0.0, 0)] {
      let angle = degrees * Double.pi / 180
      let up = V3(-cos(angle), 0, -sin(angle))
      // Independently project a point 3.1 m ahead and 18 cm to camera right.
      func raw(depth: Double, level: Double) -> Pixel {
        let drop = 1.15 - level
        let scale = 680 / (depth * cos(angle) + drop * sin(angle))
        return Pixel(
          479.5 + scale * (drop * cos(angle) - depth * sin(angle)), 269.5 - scale * 0.18)
      }
      let ball = raw(depth: 3.1, level: radius + Double(tee) / 1000)
      let fix = try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: 115, teeMM: tee)
      XCTAssertEqual(fix.ballRaw.distance(ball), 0, accuracy: 1e-7)
      XCTAssertEqual(fix.targetRaw.distance(raw(depth: 4.6, level: 0)), 0, accuracy: 1e-7)
      var take = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: tee == 35 ? "Driver" : "7 iron", mount: .portrait,
        capture: try clip().capture, viewpoint: .trailArm, lensCM: 115, teeMM: tee,
        alignment: fix, focalPixels: 1360, upRaw: [up.x, up.y, up.z],
        configuredReadoutSeconds: 0.002)
      take.automatic = .init(session: UUID(), sequence: 1, detectedAt: Date(), ballRaw: ball)
      XCTAssertThrowsError(try PortraitGeometry(take))
      take.automatic?.zone = PortraitZone(minX: 535, maxX: 770, minY: 150, maxY: 300)
      let g = try PortraitGeometry(take)
      XCTAssertEqual(g.eye[0], -3.1, accuracy: 1e-7)
      XCTAssertEqual(g.eye[1], -0.18, accuracy: 1e-7)
      XCTAssertEqual(g.eye[2], 1.15, accuracy: 1e-7)
      XCTAssertEqual(g.matrix[2][1], 0, accuracy: 1e-7)
      XCTAssertEqual(g.address[0] + Double(g.offset[0]), 539 - ball.y, accuracy: 1e-7)
      XCTAssertEqual(g.address[1] + Double(g.offset[1]), ball.x, accuracy: 1e-7)
      take.automatic?.ballRaw = Pixel(ball.x + 1, ball.y)
      XCTAssertThrowsError(try PortraitGeometry(take))
      take.automatic?.ballRaw = ball
      take.automatic?.zone = PortraitZone(minX: 100, maxX: 340, minY: 150, maxY: 300)
      XCTAssertThrowsError(try PortraitGeometry(take))
    }
  }

  func testZoneRejectsInvalidPoseAndBall() throws {
    func solve(_ ball: Pixel, up: V3 = V3(-1, 0, 0), height: Int = 90) throws -> FullSwingAlignment
    {
      try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: height, teeMM: 0)
    }
    let ball = Pixel(650, 200)
    XCTAssertThrowsError(try solve(ball, up: .zero))
    XCTAssertThrowsError(try solve(ball, up: V3(0, 1, 0)))
    XCTAssertThrowsError(try solve(ball, up: V3(-1, 0, .nan)))
    XCTAssertThrowsError(try solve(ball, height: 0))
    XCTAssertThrowsError(try solve(Pixel(450, 200)))
    XCTAssertThrowsError(try solve(Pixel(.nan, 200)))
    XCTAssertThrowsError(try solve(Pixel(650, -10)))
  }
}

extension PortraitAnalysisTests {
  func testZoneCompensatesForClubPerspectiveAndRejectsUnrelatedMotion() {
    func blocks(_ x: Double, travel: Double) -> [Double] {
      (0..<8).flatMap { i -> [Double] in
        [x, 0, 0, 0, 0, x - 1, x + 1, travel * Double(i) / 7, 1, 0.3]
      }
    }
    var club = blocks(0, travel: 4)
    XCTAssertTrue(PortraitSolver.alignClub(&club, across: -0.21, height: 0.90))
    XCTAssertEqual(club[70], 1.2, accuracy: 1e-6)
    XCTAssertEqual(club[75], 0.2, accuracy: 1e-6)
    XCTAssertEqual(club[76], 2.2, accuracy: 1e-6)
    var person = blocks(-15, travel: 6)
    XCTAssertFalse(PortraitSolver.alignClub(&person, across: -0.21, height: 0.90))
    var stationary = blocks(0.1, travel: 0.8)
    XCTAssertFalse(PortraitSolver.alignClub(&stationary, across: -0.21, height: 0.90))
    var absent = [Double](repeating: 0, count: 80)
    XCTAssertFalse(PortraitSolver.alignClub(&absent, across: -0.21, height: 0.90))
  }
}

extension PortraitAnalysisTests {
  func testZoneAllowsProjectedAimOffscreenButRejectsOffscreenTaps() throws {
    let line = PortraitTargetLine(nearRaw: Pixel(785.5, 269.5), farRaw: Pixel(669, 88))
    let fix = try PortraitGeometry.zoneAlignment(
      ballRaw: Pixel(718.5, 41), up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 0,
      targetLine: line)
    XCTAssertLessThan(fix.targetRaw.y, 0)
    XCTAssertThrowsError(
      try FullSwingAlignment(
        viewpoint: .trailArm, marks: [Pixel(0.92, 0.75), Pixel(1.1, 0.63)],
        up: V3(-1, 0, 0), focal: 680, lensCM: 90, teeMM: 0))
  }

  func testFoamBurstUsesPortraitPixelsAndSensorTime() throws {
    var take = try clip(readout: 0)
    take.foam = PracticeBall(grams: 7)
    let geometry = try PortraitGeometry(take)
    let setup = try geometry.foamSetup(take)
    let pose = try setup.solve()
    XCTAssertEqual(pose.range, hypot(2.5, 0.48), accuracy: 0.002)
    var wrong = setup
    wrong.portraitFoam = nil
    XCTAssertThrowsError(try wrong.solve())
    let times = (0..<60).map { Double($0) / 240 }
    let window = times[30..<46]
    let velocity = V3(32, 1, 10)
    let path = FoamBurst(ball: try XCTUnwrap(take.foam), rpm: 4000, tilt: 0)
      .positions(velocity, times: (1...8).map { Double($0) / 240 })
    var rows = [[Double]]()
    for (i, step) in path.enumerated() {
      let center = pose.center + pose.forward * step.x + pose.right * step.y + pose.up * step.z
      let sensor = setup.project(center)
      rows.append([
        Double(i + 7), 539 - sensor.y - Double(geometry.offset[0]),
        sensor.x - Double(geometry.offset[1]), 2 * setup.ballRadius * setup.focal / center.z, 1,
      ])
    }
    let track = try geometry.foamDetections(rows, times: window)
    let launch = try XCTUnwrap(Estimator.stableFoamFit(track, setup))
    XCTAssertEqual(launch.mph, simd_length(velocity) / 0.44704, accuracy: 0.05)
    XCTAssertEqual(launch.impactSeconds, times[36], accuracy: 0.00001)
    XCTAssertEqual(launch.direction, atan2(1.0, 32.0) * 180 / .pi, accuracy: 0.01)
    let sweep = try PortraitGeometry(clip())
    let shifted = try sweep.foamDetections(rows, times: window)
    XCTAssertEqual(
      shifted[0].time, times[37] + 0.0025 * ((track[0].pixel.y + 0.5) / 540 - 0.5),
      accuracy: 1e-10)
    XCTAssertThrowsError(try geometry.foamDetections([[16, 20, 30, 10, 1]], times: window))
  }

  @MainActor func testPortraitFoamAutoSavesOnlyClubImpactAndKeepsOriginalScore() throws {
    var setup = try clip(club: "6 iron")
    setup.foam = PracticeBall(grams: 7)
    let session = Session()
    var round = RoundRecord(.range)
    round.portrait = true
    round.portraitFoam = setup.foam
    session.open(round)
    let zone = PortraitZone.drawing(from: Pixel(0.7, 0.7), to: Pixel(0.8, 0.8))
    let monitor = try PortraitMonitor(
      setup: setup, session: round.id, sequence: 0,
      ballOnly: nil, zone: zone
    ) { _ in }
    var take = monitor.makeClip(
      ball: try XCTUnwrap(setup.alignment).ballRaw, up: V3(setup.upRaw),
      info: setup.capture, date: Date())
    XCTAssertEqual(take.foam, setup.foam)
    take.clock = try FullSwingClock(times: (0..<60).map { Double($0) / 240 }, requestedFPS: 240)
    try FileManager.default.createDirectory(at: take.folder, withIntermediateDirectories: true)
    defer {
      try? FileManager.default.removeItem(at: take.folder)
      if let shot = session.saved.first(where: { $0.id == take.id }) {
        try? FileManager.default.removeItem(at: shot.folder)
      }
    }
    try take.write()
    try Data().write(to: take.movie)
    func estimate(_ error: Double, manual: Bool = false) -> PortraitAnalysis {
      let launch = Launch(
        mph: 74, elevation: 22.654, direction: 0.410,
        impactSeconds: 0.12, medianPixelError: 0.4)
      let raw = Analysis(times: [], track: [], launch: launch, status: "Foam launch")
      let foam = ClubLab.project(
        raw, club: take.club,
        delivery: .init(speed: 84, path: 2, attack: -4, speedError: error, count: 10))
      return PortraitAnalysis(
        clipID: take.id, model: PortraitAnalysis.foamVersion,
        frame: 29, manual: manual, addressRefined: false, values: [74, 22.654, 0.410],
        track: [[7, 220, 120, 10, 1]], optical: nil, flight: nil, foam: foam)
    }
    let play = PortraitPlay()
    play.receive(.departure(take.id))
    play.receive(.saved(take))
    play.analyzed(take, .success(estimate(9)))
    XCTAssertEqual(play.missedID, take.id)
    XCTAssertTrue(play.feedback.contains("Foam tracked"))
    XCTAssertTrue(play.feedback.contains("Unscored"))
    XCTAssertTrue(play.feedback.contains("Video saved"))
    XCTAssertNil(play.reading)
    XCTAssertEqual(play.reads, 0)
    XCTAssertThrowsError(try PortraitPlay.saveShot(take, estimate(9), in: session))
    XCTAssertThrowsError(try PortraitPlay.saveShot(take, estimate(4, manual: true), in: session))
    XCTAssertTrue(session.currentShots.isEmpty)
    var result = estimate(4)
    let locked = try XCTUnwrap(take.alignment).ballRaw
    result.refinedFoamBall = Pixel(locked.x + 2, locked.y + 3)
    XCTAssertThrowsError(
      try PortraitGeometry(take).foamSetup(take, refinedBall: Pixel(locked.x + 12, locked.y)))
    var review = take
    review.automatic?.reviewOnly = true
    XCTAssertThrowsError(try PortraitPlay.saveShot(review, result, in: session))
    var mismatched = result
    mismatched.foam?.clubDelivery = .init(
      speed: 70, path: 2, attack: -4, speedError: 4, count: 10)
    XCTAssertThrowsError(try PortraitPlay.saveShot(take, mismatched, in: session))
    let payload = try PortraitPlay.saveShot(take, result, in: session)
    XCTAssertEqual(try XCTUnwrap(payload["speed"] as? Double), 109.652, accuracy: 0.001)
    XCTAssertEqual(try XCTUnwrap(payload["loft"] as? Double), 23.5381, accuracy: 0.001)
    XCTAssertEqual(try XCTUnwrap(payload["direction"] as? Double), 0.3526, accuracy: 0.001)
    XCTAssertEqual(payload["aero"] as? [Double], RegulationFlight.flightProfile)
    XCTAssertThrowsError(try PortraitPlay.saveShot(take, result, in: session))
    try JSONEncoder().encode(estimate(9, manual: true)).write(to: PortraitAnalysis.url(take))
    let reviewed = try XCTUnwrap(PortraitAnalysis.saved(take))
    XCTAssertNil(reviewed.projection)
    let original = try XCTUnwrap(Store.list().first { $0.id == take.id })
    XCTAssertEqual(original.calibration.foam, setup.foam)
    XCTAssertEqual(original.calibration.ball, result.refinedFoamBall)
    XCTAssertEqual(original.loadPortraitClip()?.alignment?.ballRaw, locked)
    XCTAssertEqual(original.analysis?.launch?.mph, 74)
    XCTAssertEqual(try XCTUnwrap(original.launchForPlay).speed, 109.652, accuracy: 0.001)
    XCTAssertNil(original.rangeFlight)
    var mixed = original
    mixed.analysis?.clubDelivery = nil
    XCTAssertNil(mixed.launchForPlay)
  }

  func testShadowCannotOverrideLiveFlightOrLaunch() throws {
    var station = Array(repeating: 0.0, count: 128)
    let values = [96.0, 18, 1, 76, 22, -3, 1, -2, 0, 0, 3100, 4]
    station.replaceSubrange(0..<12, with: values)
    XCTAssertNil(PortraitSolver.comparison(station))
    XCTAssertNil(PortraitSolver.comparison([]))
    station[39] = 1
    guard
      FileManager.default.fileExists(
        atPath: PortraitAnalysis.directory.appending(path: "PortraitShadow.bin").path)
    else {
      XCTAssertNil(PortraitSolver.comparison(station))
      return
    }
    let comparison = try XCTUnwrap(PortraitSolver.comparison(station))
    XCTAssertEqual(Array(comparison.prefix(3)), Array(values.prefix(3)))
    XCTAssertNotEqual(comparison, values)
    let result = PortraitAnalysis(
      clipID: UUID(), model: PortraitAnalysis.version, frame: 9,
      manual: false, addressRefined: false, values: values, track: [], optical: nil,
      flight: try PortraitAnalysis.project(values), historyV1: comparison)
    XCTAssertEqual(result.projection?.launch.rpm, values[10])
    XCTAssertEqual(result.values, values)
  }

  func testLegacyEstimateSharesOriginalUntilReanalyzed() throws {
    var take = try clip()
    take.clock = try FullSwingClock(times: [0, 1.0 / 240], requestedFPS: 240)
    try FileManager.default.createDirectory(at: take.folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: take.folder) }
    func data(_ model: String) throws -> Data {
      try JSONEncoder().encode(
        PortraitAnalysis(
          clipID: take.id, model: model, frame: 1, manual: false, addressRefined: false,
          values: Array(repeating: 1, count: 12), track: [], optical: nil, flight: nil))
    }
    let legacy = take.folder.appending(path: "trail-arm-v2.json")
    let old = try data("trail-arm-v2")
    try old.write(to: legacy)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), legacy)
    XCTAssertEqual(PortraitAnalysis.saved(take)?.model, "trail-arm-v2")
    let previous = take.folder.appending(path: "trail-arm-v3.json")
    let v3 = try data("trail-arm-v3")
    try v3.write(to: previous)
    try Data([0]).write(to: PortraitAnalysis.url(take))
    XCTAssertEqual(PortraitAnalysis.saved(take)?.model, "trail-arm-v3")
    XCTAssertEqual(PortraitAnalysis.savedURL(take), previous)
    let v5 = take.folder.appending(path: "trail-arm-v5.json")
    let previousBytes = try data("trail-arm-v5")
    try previousBytes.write(to: v5)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), v5)
    let v6 = take.folder.appending(path: "trail-arm-v6.json")
    let v6Bytes = try data("trail-arm-v6")
    try v6Bytes.write(to: v6)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), v6)
    XCTAssertNotEqual(PortraitAnalysis.url(take), v6)
    try data(PortraitAnalysis.version).write(to: PortraitAnalysis.url(take))
    XCTAssertEqual(PortraitAnalysis.savedURL(take), PortraitAnalysis.url(take))
    XCTAssertEqual(try Data(contentsOf: v5), previousBytes)
    XCTAssertEqual(try Data(contentsOf: v6), v6Bytes)
    XCTAssertEqual(try Data(contentsOf: previous), v3)
    XCTAssertEqual(PortraitAnalysis.savedURL(take), PortraitAnalysis.url(take))
    XCTAssertEqual(PortraitAnalysis.saved(take)?.model, PortraitAnalysis.version)
    XCTAssertEqual(try Data(contentsOf: legacy), old)
  }
}
