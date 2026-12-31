import AVFoundation
import XCTest
import simd

@testable import SwingScope

final class FullSwingTests: XCTestCase {
  private var portraitCapture: CaptureInfo {
    CaptureInfo(
      fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
      camera: "Test camera", demo: false)
  }

  func testFrameFocalScalesOnceAndFallsBackToTheActiveFormat() {
    let base = MainCameraOptics.format(nominal: 72, corrected: 66)
    XCTAssertEqual(base.source, .correctedFormat)
    XCTAssertEqual(base.fieldOfView, 66, accuracy: 1e-8)
    let nominal = MainCameraOptics.format(nominal: 72, corrected: .nan)
    XCTAssertEqual(nominal.source, .format)
    XCTAssertEqual(nominal.fieldOfView, 72, accuracy: 1e-8)
    func matrix(_ focal: Float) -> Data {
      var m = matrix_identity_float3x3
      m[0].x = focal
      m[1].y = focal
      return withUnsafeBytes(of: m) { Data($0) }
    }
    let first = base.reading(matrix: matrix(1360), width: 1920)
    XCTAssertEqual(first.source, .frame)
    XCTAssertEqual(first.focal, 680)
    XCTAssertEqual(base.reading(matrix: matrix(684), width: 960).focal, 684)
    XCTAssertEqual(base.reading(matrix: matrix(1352), width: 1920).focal, 676)
    for bytes in [nil, Data(count: 4), matrix(.nan), matrix(-1), matrix(.infinity)] {
      XCTAssertEqual(base.reading(matrix: bytes, width: 1920).source, .correctedFormat)
    }
  }

  func testSideProgressOnlyFillsOnAcceptedGeometryAndCadence() {
    for position in [StereoCalibration.Position.trail, .lead] {
      var window = SideBallWindow()
      var cadence = StereoCadence()
      let center = Pixel(456, 351)
      let tilt = (position == .trail ? 20.0 : 55.0) * .pi / 180
      for n in 0...264 {
        let time = Double(n) / 240
        cadence.append(time)
        guard n % 12 == 0 else { continue }
        let reading = BallProbeReading(height: n == 264 ? nil : 0.9, center: center, time: time,
          up: n < 156 ? V3(0, 1, 0) : V3(0, cos(tilt), -sin(tilt)), focal: 1360, cadence: cadence)
        let trial = window.observe(reading, at: center, position: position, now: time + 0.02)
        XCTAssertEqual(window.stableCount == 6, trial != nil)
        if n == 60 { XCTAssertEqual(window.stableCount, 5) }
        if n == 240 { XCTAssertNotNil(trial) }
        if n == 264 { XCTAssertEqual(window.stableCount, 0) }
      }
    }
  }

  func testMixedFocalSourcesCannotMakeOneBallLock() throws {
    var window = SideBallWindow()
    var cadence = StereoCadence()
    let center = Pixel(456, 351)
    var trial: StereoTrial?
    for n in 0...240 {
      let time = Double(n) / 240
      cadence.append(time)
      guard n % 24 == 0 else { continue }
      let reading = BallProbeReading(height: 0.8, center: center, time: time,
        up: simd_normalize(V3(0, 1, -0.35)), focal: 1360, cadence: cadence,
        focalSource: n < 120 ? .format : .frame)
      trial = window.observe(reading, at: center, position: .trail, now: time + 0.02)
      if n < 240 { XCTAssertNil(trial) }
    }
    let encoded = try JSONEncoder().encode(XCTUnwrap(trial))
    let decoded = try JSONDecoder().decode(StereoTrial.self, from: encoded)
    XCTAssertEqual(decoded.ballSetup?.focalSource, .frame)
    XCTAssertTrue(decoded.handoffPassed)
    XCTAssertFalse(decoded.measuredIntrinsics)
  }

  func testNativeBallProbeUsesSensorFocalAndRefinesCenter() throws {
    let ctx = try XCTUnwrap(CGContext(
      data: nil, width: 1920, height: 1080, bitsPerComponent: 8, bytesPerRow: 1920 * 4,
      space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    ctx.setFillColor(gray: 0.10, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: 1920, height: 1080))
    let blank = try XCTUnwrap(ctx.makeImage())
    // Project the tangent cone of a regulation ball into native sensor pixels.
    let up = V3(-1, 0, 0), focal = 1360.0
    let center = V3(0.90 - radius, 0.23, 2.5)
    let axis = simd_normalize(center)
    let a = simd_normalize(simd_cross(axis, up)), b = simd_cross(axis, a)
    let slope = tan(asin(radius / simd_length(center)))
    for i in 0..<180 {
      let angle = Double(i) * .pi / 90
      let ray = axis + slope * (cos(angle) * a + sin(angle) * b)
      let p = CGPoint(x: 960 + focal * ray.x / ray.z, y: 540 + focal * ray.y / ray.z)
      if i == 0 { ctx.move(to: p) } else { ctx.addLine(to: p) }
    }
    ctx.closePath()
    ctx.setFillColor(gray: 1, alpha: 1)
    ctx.fillPath()
    let frame = try XCTUnwrap(ctx.makeImage())
    let expected = Pixel(479.5 + focal * center.x / (2 * center.z), 269.5 - focal * center.y / (2 * center.z))
    let seed = Pixel(expected.x + 0.7, expected.y - 0.6)
    var cadence = StereoCadence()
    for index in 0...144 { cadence.append(Double(index) / 240) }
    func probe(_ image: CGImage?) -> BallProbeReading {
      BallProbeReading.measure(image, at: seed, time: 0.6, up: up, focal: focal, cadence: cadence)
    }
    let reading = probe(frame)
    XCTAssertEqual(try XCTUnwrap(reading.height), 0.90, accuracy: 0.015)
    XCTAssertLessThan(reading.center.distance(expected), 0.20)
    XCTAssertEqual(reading.focal, focal)
    XCTAssertEqual(reading.time, reading.cadence.last)
    XCTAssertTrue(reading.cadence.sustained240)
    XCTAssertNil(probe(blank).height)
    XCTAssertNil(probe(nil).height)
  }

  func testContinuousPoseHistoryMarksUnavailableAndStaleGravity() throws {
    let legacy = Data(#"{"frames":12,"seconds":0.55,"gaps":1}"#.utf8)
    var timing = try JSONDecoder().decode(RecordingTiming.self, from: legacy)
    XCTAssertNil(timing.poseSamples)
    var poses = RecordingPoses()
    XCTAssertNil(poses.samples)
    let up = V3(0, 0.8, -0.6)
    poses.observe(at: 0, up: up, motionTimestamp: 12345)
    poses.observe(at: 0.25, up: up, motionTimestamp: 12345)
    poses.observe(at: 0.5, up: up, motionTimestamp: 12345)
    poses.observe(at: 1, up: .zero, motionTimestamp: nil)
    poses.observe(at: 1.5, up: V3(.nan, 0, 0), motionTimestamp: 12346)
    poses.observe(at: 2.1, up: up, motionTimestamp: 12347)
    poses.observe(at: 2.1, up: .zero, motionTimestamp: nil)
    poses.observe(at: 1, up: .zero, motionTimestamp: nil)
    poses.observe(at: .infinity, up: .zero, motionTimestamp: nil)
    timing.poseSamples = poses.samples
    let json = try JSONEncoder().encode(timing)
    let decoded = try JSONDecoder().decode(RecordingTiming.self, from: json)
    let samples = try XCTUnwrap(decoded.poseSamples)
    XCTAssertEqual(samples.map(\.seconds), [0, 0.5, 1, 1.5, 2.1])
    XCTAssertEqual(samples.map(\.upRaw), [up, nil, nil, nil, up])
  }

  func testContinuousPoseHistoryStaysBoundedAcrossLongTakes() throws {
    var poses = RecordingPoses()
    let count = RecordingPoses.limit * 4
    for i in 0...count {
      let t = Double(i) * 0.5
      poses.observe(at: t, up: V3(-1, 0, 0), motionTimestamp: t)
    }
    let end = Double(count) * 0.5 + 0.125
    poses.observe(at: end, up: V3(0, 1, 0), motionTimestamp: end)
    let samples = try XCTUnwrap(poses.samples)
    XCTAssertLessThanOrEqual(samples.count, RecordingPoses.limit)
    XCTAssertEqual(samples.first?.seconds, 0)
    XCTAssertEqual(samples.last?.seconds, end)
    XCTAssertEqual(samples.last?.upRaw, V3(0, 1, 0))
    XCTAssertTrue(zip(samples, samples.dropFirst()).allSatisfy { $0.seconds < $1.seconds })
  }

  @MainActor func testContinuousArchiveKeepsCalibrationWithoutInventingAShot() throws {
    var clip = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: portraitCapture, viewpoint: .trailArm, lensCM: 107, teeMM: 0,
      alignment: nil, focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: 0.002)
    var zone = PortraitZone.suggested(low: true)
    zone.targetLine = PortraitTargetLine(nearRaw: Pixel(785, 270), farRaw: Pixel(650, 270))
    clip.continuous = .init(zone: zone, lensFeet: 3.5)
    XCTAssertTrue(clip.summary.contains("unfinished"))
    var timing = RecordingTiming()
    timing.append(at: 0, fps: 240)
    timing.append(at: 3661.2, fps: 240)
    clip.continuous?.timing = timing
    clip.interrupted = true
    clip.continuous?.stopReason = "Recording interrupted"
    let owner = UUID()
    clip.golferID = owner
    defer { try? FileManager.default.removeItem(at: Store.library(for: owner)) }
    try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
    try Data([1]).write(to: clip.movie)
    try clip.write()
    let copy = try XCTUnwrap(FullSwingClip.recent(for: owner).first)
    XCTAssertEqual(copy.id, clip.id)
    XCTAssertFalse(FullSwingClip.recent().contains { $0.id == clip.id })
    XCTAssertTrue(FullSwingClip.recent(for: UUID()).isEmpty)
    XCTAssertEqual(copy.continuous?.zone, zone)
    XCTAssertEqual(copy.continuous?.lensFeet, 3.5)
    XCTAssertEqual(copy.continuous?.stopReason, "Recording interrupted")
    XCTAssertTrue(copy.summary.contains("01:01:01"))
    XCTAssertTrue(copy.summary.contains("Check video"))
    XCTAssertNil(copy.continuous?.lastProgressBeforeMountChange)
    let movedUp = V3(-0.85, 0.52, 0)
    clip.markMountChange(recording: false, up: movedUp)
    clip.markMountChange(recording: true, up: .zero)
    XCTAssertFalse(clip.mountChanged)
    XCTAssertNil(clip.continuous?.lastProgressBeforeMountChange)
    clip.markMountChange(recording: true, up: movedUp)
    timing.append(at: 3663, fps: 240)
    clip.continuous?.timing = timing
    clip.markMountChange(recording: true, up: movedUp)
    let moved = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(clip))
    XCTAssertTrue(moved.mountChanged)
    XCTAssertEqual(moved.continuous?.lastProgressBeforeMountChange, 3661.2)
    XCTAssertTrue(moved.summary.contains("Check mount near 3661 s"))
    XCTAssertTrue(moved.summary.contains("Check video"))
    XCTAssertTrue(copy.manuallyKept)
    XCTAssertNil(copy.clock)
    XCTAssertNil(copy.automatic)
    XCTAssertFalse(StudyReview.supported(copy))
  }

  func testRecordingHintsUseLiveAnglesWithoutRejectingVideo() {
    func up(_ down: Double, _ roll: Double = 0) -> V3 {
      let t = down * .pi / 180
      let r = roll * .pi / 180
      return V3(sin(r) * cos(t), cos(r) * cos(t), -sin(t))
    }
    let low = up(39, 5)
    XCTAssertTrue(FullSwingMount.landscape.orientedForVideo(low))
    XCTAssertEqual(FullSwingViewpoint.lead.scoringAngleHint(up: low),
      StrikeProcessor.alignment(tilt: 39, roll: 5))
    XCTAssertNotNil(FullSwingViewpoint.lead.scoringAngleHint(up: up(52, 5)))
    XCTAssertNil(FullSwingViewpoint.lead.scoringAngleHint(up: up(52)))
    XCTAssertNil(FullSwingViewpoint.rear.scoringAngleHint(up: up(24)))
    XCTAssertNotNil(FullSwingViewpoint.rear.scoringAngleHint(up: up(52)))
    XCTAssertNil(FullSwingViewpoint.lead.scoringAngleHint(up: .zero))
    XCTAssertNil(FullSwingViewpoint.trailArm.scoringAngleHint(up: up(52)))
  }

  func testVideoMountAllowsHighLeadWithoutChangingGameCalibration() {
    let down = 58.0 * Double.pi / 180
    let up = V3(0, cos(down), -sin(down))
    XCTAssertNil(FullSwingMount(up: up))
    XCTAssertTrue(FullSwingMount.landscape.orientedForVideo(up))
    XCTAssertFalse(FullSwingMount.portrait.orientedForVideo(up))
    XCTAssertFalse(FullSwingMount.landscape.orientedForVideo(V3(0, -1, 0)))
    XCTAssertFalse(FullSwingMount.landscape.orientedForVideo(.zero))
    XCTAssertFalse(FullSwingMount.landscape.orientedForVideo(V3(-1, 0, 0)))
  }

  func testSideEditorUsesLandscapeCoordinatesForTapsDragsAndResizing() {
    let size = CGSize(width: 480, height: 270)
    for view in [FullSwingViewpoint.rear, .lead] {
      let tap = CGPoint(x: 140, y: 155)
      let moved = view.adjusting(view.suggestedZone(), from: tap, to: tap, in: size)
      XCTAssertTrue(moved.valid)
      XCTAssertEqual(moved.center, view.rawPoint(Pixel(140.0 / 480, 155.0 / 270)))
      let dragged = view.adjusting(moved, from: tap, to: CGPoint(x: 170, y: 140), in: size)
      XCTAssertEqual(dragged.center, Pixel(339.5, 279.5))
      let corner = CGPoint(x: Double(dragged.minX) / 2, y: Double(dragged.minY) / 2)
      let resized = view.adjusting(dragged, from: corner,
        to: CGPoint(x: corner.x - 10, y: corner.y - 10), in: size)
      XCTAssertTrue(resized.valid)
      XCTAssertEqual(resized.maxX, dragged.maxX)
      XCTAssertEqual(resized.maxY, dragged.maxY)
      XCTAssertEqual(resized.minX, dragged.minX - 20)
      XCTAssertEqual(resized.minY, dragged.minY - 20)
    }
  }

  #if targetEnvironment(simulator)
    @MainActor func testRecordOnlyAllPositionsKeepOptionalGeometryAndNeverStartPlay() throws {
      let suite = "video-setup-" + UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      for position in [PhonePosition.behind, .trail, .lead] {
        let view = FullSwingViewpoint(position: position)
        let recorder = FullSwingRecorder(viewpoint: view, defaults: defaults, recordOnly: true)
        XCTAssertTrue(recorder.selectClub(""))
        XCTAssertFalse(recorder.canRecordVideo)
        XCTAssertNil(recorder.collectionClip(quick: true))
        recorder.prepareRecordingFixture()
        XCTAssertTrue(recorder.canRecordVideo)
        XCTAssertNil(recorder.search)
        XCTAssertFalse(recorder.canCollect)
        XCTAssertFalse(recorder.canStart(.course))
        XCTAssertNil(recorder.heightFeet, "Do not use another position's saved height")
        let unmarked = try XCTUnwrap(recorder.collectionClip(quick: true))
        XCTAssertNil(unmarked.lensCM)
        XCTAssertNil(unmarked.teeMM)
        XCTAssertNil(unmarked.continuous?.zone)
        XCTAssertNil(unmarked.continuous?.lensFeet)
        XCTAssertTrue(unmarked.manuallyKept)
        XCTAssertTrue(unmarked.club.isEmpty)
        XCTAssertEqual(unmarked.archiveTitle, "Record only · \(position.label) · \(unmarked.capture.fps) fps")
        XCTAssertNil(unmarked.automatic)
        XCTAssertEqual(unmarked.mount, position == .behind ? .portrait : .landscape)
        recorder.enterHeight(position == .lead ? "6.25" : "3.5")
        XCTAssertTrue(recorder.selectClub("PW"))
        XCTAssertEqual(recorder.collectionClip(quick: true)?.club, "PW")
        recorder.setZone(view.suggestedZone())
        recorder.toggleLine()
        XCTAssertFalse(recorder.selectClub("Driver"))
        let near: Pixel
        let far: Pixel
        switch position {
        case .behind: near = Pixel(768, 250); far = Pixel(652, 250)
        case .trail: near = Pixel(384, 432); far = Pixel(480, 270)
        case .lead: near = Pixel(240, 324); far = Pixel(720, 324)
        }
        recorder.markFloor(near)
        XCTAssertFalse(recorder.canCollect)
        XCTAssertTrue(recorder.canRecordVideo)
        XCTAssertNil(recorder.collectionClip(quick: true)?.lensCM)
        recorder.markFloor(far)
        XCTAssertTrue(recorder.canCollect, recorder.message(for: .practice))
        XCTAssertTrue(recorder.selectClub("Driver"))
        let marked = try XCTUnwrap(recorder.collectionClip(quick: false))
        XCTAssertEqual(marked.club, "Driver")
        XCTAssertTrue(recorder.selectClub(""))
        XCTAssertEqual(recorder.collectionClip(quick: false)?.club, "")
        XCTAssertEqual(marked.club, "Driver")
        let saved = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(marked))
        XCTAssertEqual(saved.viewpoint?.position, position)
        XCTAssertEqual(saved.archiveTitle, "Record only · Driver · \(position.label) · \(saved.capture.fps) fps")
        XCTAssertEqual(saved.continuous?.zone?.targetLine, PortraitTargetLine(nearRaw: near, farRaw: far))
        XCTAssertNotNil(saved.continuous?.zone?.footprint)
        XCTAssertEqual(saved.continuous?.lensFeet, position == .lead ? 6.25 : 3.5)
        XCTAssertEqual(saved.lensCM, position == .lead ? 191 : 107)
        XCTAssertNil(saved.alignment)
        XCTAssertFalse(StudyReview.supported(saved))
        let reopened = FullSwingRecorder(viewpoint: view, defaults: defaults, recordOnly: true)
        XCTAssertEqual(reopened.heightFeet, saved.continuous?.lensFeet)
        XCTAssertNil(reopened.zone)
      }
    }
  #endif

  func testPracticeMatOnWiderLensKeepsVideoWithoutScoring() throws {
    let up = V3(-1, 0, 0)
    let line = PortraitTargetLine(nearRaw: Pixel(750, 270), farRaw: Pixel(615, 270))
    for marks in [nil, line] {
      let heading = try PortraitGeometry.zoneForward(marks, up: up, focal: 600, lensCM: 90)
      XCTAssertEqual(heading.z, 1, accuracy: 0.001)
      XCTAssertThrowsError(try PortraitGeometry.zoneAlignment(
        ballRaw: Pixel(700, 270), up: up, focal: 600, lensCM: 90, teeMM: 0, targetLine: marks))
    }
  }

  func testMeasuredAimShowsSignedAngleInUprightPreview() throws {
    // A horizontal camera facing a line 2–4 m ahead. On the upright
    // display, increasing lateral position decreases the sensor row.
    for degrees in [-8.0, 0.0, 12.0] {
      let side = 2 * tan(degrees * .pi / 180)
      let line = PortraitTargetLine(
        nearRaw: Pixel(479.5 + 680 * 0.9 / 2, 269.5),
        farRaw: Pixel(479.5 + 680 * 0.9 / 4, 269.5 - 680 * side / 4))
      XCTAssertEqual(
        try PortraitGeometry.floorAimDegrees(line, up: V3(-1, 0, 0), focal: 680, lensCM: 90),
        degrees, accuracy: 1e-7)
    }
  }

  func testPortraitProjectsActualHeightForEveryClubAndKeepsFloorAim() throws {
    let up = V3(-1, 0, 0)
    let line = PortraitTargetLine(nearRaw: Pixel(785.5, 269.5), farRaw: Pixel(650, 269.5))
    let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
    let clubs = ClubBag.groups.flatMap(\.clubs)
    XCTAssertEqual(Set(clubs).count, 39)
    XCTAssertEqual(Calibration.teeRangeMM, PortraitSolver.teeRangeMM)
    let gaps = [0, 1, 13, 35, 60, 70, 102]
    for (club, tee) in clubs.flatMap({ name in gaps.map { (name, $0) } }) {
      // Project a ball 2.5 m ahead of a 90 cm lens. Changing the elevation
      // should not move the recovered camera or the floor aim.
      let drop = 0.9 - radius - Double(tee) / 1000
      let ball = Pixel(479.5 + 680 * drop / 2.5, 269.5 - 680 * 0.2 / 2.5)
      let fix = try PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: 680, lensCM: 90, teeMM: tee, targetLine: line)
      let clip = FullSwingClip(
        id: UUID(), requestedAt: Date(), club: club, mount: .portrait, capture: portraitCapture,
        viewpoint: .trailArm, lensCM: 90, teeMM: tee, alignment: fix, focalPixels: 1360,
        upRaw: [-1, 0, 0], configuredReadoutSeconds: nil,
        automatic: .init(
          session: UUID(), sequence: 1, detectedAt: Date(), ballRaw: ball, zone: zone))
      let saved = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(clip))
      let geometry = try PortraitGeometry(saved)
      XCTAssertEqual(geometry.teeMM, tee)
      XCTAssertEqual(geometry.eye[0], -2.5, accuracy: 1e-7)
      XCTAssertEqual(geometry.eye[1], -0.2, accuracy: 1e-7)
      XCTAssertEqual(geometry.matrix[0][0], 0, accuracy: 1e-7)
      XCTAssertNil(PortraitClubSelection(club, teeMM: tee).problem)
    }
    for invalid in [-1, 103] {
      XCTAssertNotNil(PortraitClubSelection("Driver", teeMM: invalid).problem)
      XCTAssertThrowsError(
        try PortraitGeometry.zoneAlignment(
          ballRaw: Pixel(710, 215), up: up, focal: 680, lensCM: 90, teeMM: invalid))
    }
  }

  @MainActor func testPortraitSetupSurvivesNewSessionAndHonorsRoundBall() throws {
    let suite = "portrait-setup-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    defaults.set("3 wood", forKey: ClubBag.key)
    let preset = FileManager.default.temporaryDirectory.appending(path: suite)
    defer { try? FileManager.default.removeItem(at: preset) }
    func camera(_ round: RoundRecord? = nil) -> FullSwingRecorder {
      FullSwingRecorder(viewpoint: .trailArm, resume: round, defaults: defaults, preset: preset)
    }
    XCTAssertFalse(camera().useFoam)
    XCTAssertEqual(camera().club, "3 wood")
    let foam = PracticeBall(grams: 7)
    try JSONEncoder().encode(PortraitSetup(club: "PW", useFoam: true, profile: foam))
      .write(to: preset)
    let first = camera()
    XCTAssertTrue(first.useFoam)
    XCTAssertEqual(first.profile, foam)
    XCTAssertEqual(first.club, "PW")
    first.selectClub("7 iron")
    first.rememberSetup()
    let next = camera()
    XCTAssertTrue(next.useFoam)
    XCTAssertEqual(next.profile, foam)
    XCTAssertEqual(next.club, "7 iron")
    XCTAssertEqual(ClubBag.current(defaults: defaults), "3 wood")

    var round = RoundRecord(.range)
    round.portrait = true
    let regulation = camera(round)
    XCTAssertFalse(regulation.useFoam)
    regulation.rememberSetup()
    XCTAssertTrue(camera().useFoam)
    round.portraitFoam = PracticeBall(grams: 5)
    XCTAssertEqual(camera(round).profile.grams, 5)
    next.useFoam = false
    next.selectClub("Driver")
    next.rememberSetup()
    XCTAssertFalse(camera().useFoam)
    XCTAssertEqual(camera().profile, foam)
    XCTAssertEqual(camera().club, "Driver")
    XCTAssertEqual(camera().teeMM, 35)
    XCTAssertTrue(camera(round).useFoam)
    XCTAssertEqual(camera(round).profile.grams, 5)
  }

  @MainActor func testBehindRemembersExplicitSelectionAcrossResumeAndKeepsGuestSeparate() throws {
    let suite = "behind-club-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let owner = UUID()
    let preset = FileManager.default.temporaryDirectory.appending(path: suite)
    func camera(_ id: UUID? = nil, resume: RoundRecord? = nil) -> FullSwingRecorder {
      FullSwingRecorder(viewpoint: .trailArm, golferID: id, resume: resume, defaults: defaults, preset: preset)
    }
    defaults.set("3 wood", forKey: ClubBag.key)
    defaults.set("5 iron", forKey: ClubBag.key(for: owner))
    let guest = camera()
    XCTAssertTrue(guest.selectClub("PW"))
    guest.setTeeHeight(6)
    guest.rememberSetup()
    let player = camera(owner)
    XCTAssertEqual(player.club, "5 iron")
    XCTAssertTrue(player.selectClub("PW"))
    XCTAssertEqual(player.teeMM, 0)
    XCTAssertTrue(player.selectClub("Driver"))
    player.setTeeHeight(41)
    player.rememberSetup()
    XCTAssertEqual(ClubBag.current(for: owner, defaults: defaults), "Driver")
    XCTAssertEqual(camera(owner).teeMM, 41)
    XCTAssertEqual(camera().club, "PW")
    XCTAssertEqual(camera().teeMM, 6)
    let resumed = camera(resume: RoundRecord(.range, camera: .swing))
    XCTAssertTrue(resumed.selectClub("7 iron"))
    resumed.rememberSetup()
    XCTAssertEqual(camera().club, "7 iron")
    XCTAssertEqual(camera(owner).club, "Driver")
    XCTAssertEqual(ClubBag.current(defaults: defaults), "3 wood")
    XCTAssertFalse(resumed.selectClub("unknown"))
    XCTAssertFalse(resumed.selectClub(""))
    XCTAssertEqual(camera().club, "7 iron")
  }

  @MainActor func testRecordOnlyLabelsSupportClearAndDoNotSelectAClubForPlay() throws {
    let suite = "video-label-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let owner = UUID()
    defaults.set("7 iron", forKey: ClubBag.key(for: owner))
    func video(_ viewpoint: FullSwingViewpoint, owner: UUID? = nil) -> FullSwingRecorder {
      FullSwingRecorder(viewpoint: viewpoint, golferID: owner, defaults: defaults, recordOnly: true)
    }
    let behind = video(.trailArm, owner: owner)
    XCTAssertTrue(behind.club.isEmpty)
    behind.useFoam = true
    XCTAssertTrue(behind.selectClub("4 hybrid"))
    XCTAssertTrue(behind.selectClub("4 hybrid"))
    XCTAssertFalse(behind.selectClub("unlisted"))
    behind.rememberSetup()
    let lead = video(.lead, owner: owner)
    XCTAssertEqual(lead.club, "4 hybrid")
    XCTAssertTrue(video(.lead).club.isEmpty)
    XCTAssertTrue(lead.selectClub(""))
    XCTAssertTrue(video(.rear, owner: owner).club.isEmpty)
    XCTAssertEqual(ClubBag.current(for: owner, defaults: defaults), "7 iron")
    XCTAssertNil(PortraitSetup.equipment(in: defaults, golferID: owner))
  }

  @MainActor func testFoamSetupPromptsForClubWithoutDeletingTheRegulationChoice() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let suite = "behind-foam-club-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    for owner: UUID? in [nil, UUID()] {
      let camera = FullSwingRecorder(viewpoint: .trailArm, golferID: owner, defaults: defaults)
      camera.useFoam = false
      XCTAssertTrue(camera.selectClub("4 hybrid"))
      camera.rememberSetup()
      camera.useFoam = true
      let setup = camera.sessionSetup(portraitCapture, id: UUID(), mode: .range)
      XCTAssertTrue(setup.club.isEmpty)
      XCTAssertEqual(camera.club, "4 hybrid")
      XCTAssertEqual(camera.sessionSetup(portraitCapture, id: UUID(), mode: .practice).club, "4 hybrid")
      camera.club = setup.club
      camera.rememberSetup()
      let next = FullSwingRecorder(viewpoint: .trailArm, golferID: owner, defaults: defaults)
      XCTAssertEqual(next.club, "4 hybrid")
    }
  }

  func testDecimalFeetKeepPrecisionForTeeAndRoundForProjection() throws {
    let height = try XCTUnwrap(PortraitLensHeight("3.5"))
    XCTAssertEqual(height.meters, 1.0668, accuracy: 1e-9)
    XCTAssertEqual(height.centimeters, 107)
    XCTAssertEqual(PortraitLensHeight(" 3,5 "), height)
    XCTAssertEqual(PortraitLensHeight("0.98")?.centimeters, 30)
    XCTAssertEqual(PortraitLensHeight("5.25")?.centimeters, 160)
    XCTAssertEqual(PortraitHeightSamples.clearance(lens: height.meters, drop: 1.0318), 35)
    for bad in ["", "0", "-1", "0.97", "5.26", "3.4.5", "3.1234", "3 ft", "nan", "3e0"] {
      XCTAssertNil(PortraitLensHeight(bad), bad)
    }
  }

  @MainActor func testEnteredCameraHeightPersistsIndependentlyOfBallAndAlignment() throws {
    let suite = "camera-height-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    func camera() -> FullSwingRecorder { FullSwingRecorder(viewpoint: .trailArm, defaults: defaults) }
    let first = camera()
    XCTAssertNil(first.lensHeight)
    first.setLensHeight(try XCTUnwrap(PortraitLensHeight("3.125")))
    first.useFoam.toggle()
    first.resetZone()
    first.rememberSetup()
    let next = camera()
    XCTAssertEqual(next.lensHeight?.feet, 3.125)
    XCTAssertEqual(next.lensCM, 95)
    XCTAssertEqual(try XCTUnwrap(next.lensReference), 0.9525, accuracy: 1e-9)
    defaults.set(500.0, forKey: PortraitLensHeight.key)
    XCTAssertNil(camera().lensHeight)
  }

  @MainActor func testUpgradeKeepsEquipmentAndDistinguishesRegulationFromMissingSettings() throws {
    let suite = "equipment-upgrade-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let preset = FileManager.default.temporaryDirectory.appending(path: suite)
    defaults.set("7 iron", forKey: ClubBag.key)
    // The earlier Strike build omitted the foam key for regulation.
    let old = #"{"lens":112,"heights":{"7 iron":4,"Driver":33},"low":false}"#
    defaults.set(Data(old.utf8), forKey: "Dimple.portraitEquipment.v1")
    PortraitSetup(club: "PW", useFoam: true, profile: PracticeBall(grams: 7)).save(to: defaults)
    func camera() -> FullSwingRecorder {
      FullSwingRecorder(viewpoint: .trailArm, defaults: defaults, preset: preset)
    }
    let first = camera()
    XCTAssertEqual(first.club, "7 iron")
    XCTAssertFalse(first.useFoam)
    XCTAssertNil(Session.liveProfile(defaults: defaults))
    XCTAssertEqual(first.lensCM, 112)
    XCTAssertNil(first.lensHeight, "A legacy default cannot confirm the physical mount height.")
    XCTAssertTrue(first.lowFraming)
    XCTAssertEqual(first.teeMM, 4)
    first.useFoam = true
    first.selectClub("Driver")
    first.rememberSetup()
    let next = camera()
    XCTAssertEqual(next.teeMM, 33)
    XCTAssertEqual(next.club, "Driver")
    XCTAssertTrue(next.useFoam)
    XCTAssertEqual(next.profile.grams, 7)
    // An unavailable foam club must not replace the approved preset.
    XCTAssertFalse(next.selectClub("4 hybrid"))
    XCTAssertEqual(next.club, "Driver")
    XCTAssertTrue(next.selectClub("4 hybrid", practice: true))
    next.setTeeHeight(102)
    next.rememberSetup()
    XCTAssertEqual(camera().club, "Driver")
    XCTAssertEqual(camera().teeMM, 33)
    XCTAssertNil(PortraitSetup.equipment(in: defaults)?.heights["4 hybrid"])
    XCTAssertEqual(ClubBag.current(defaults: defaults), "7 iron")
    XCTAssertNil(next.zone)
    XCTAssertTrue(next.marks.isEmpty)
  }

  @MainActor func testSharedBallMigratesFoamAndKeepsRegulationAndSavedRoundsDistinct() throws {
    let suite = "camera-ball-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let foam = PracticeBall(grams: 7)
    let next = PracticeBall(material: .sponge, grams: 5, diameterMM: 42)
    defaults.set("Regulation", forKey: "SwingScope.practiceBall")
    defaults.set(true, forKey: "SwingScope.opticalOnly")
    PortraitSetup(club: "PW", useFoam: true, profile: foam).save(to: defaults)
    XCTAssertEqual(Session.liveProfile(defaults: defaults), foam)

    func behind(_ round: RoundRecord? = nil) -> FullSwingRecorder {
      FullSwingRecorder(viewpoint: .trailArm, resume: round, defaults: defaults)
    }
    behind().rememberSetup()
    let trail = Session()
    trail.demo = false
    trail.calibration = Session.liveSetup(defaults: defaults)
    XCTAssertEqual(trail.calibration.foam, foam)
    XCTAssertEqual(trail.calibration.opticalOnly, false)
    trail.selectBall(nil, defaults: defaults)
    XCTAssertEqual(trail.calibration.opticalOnly, true)
    XCTAssertNil(Session.liveProfile(defaults: defaults))
    XCTAssertFalse(behind().useFoam)
    XCTAssertEqual(SetupBallPreference.foamProfile(defaults), foam)
    trail.selectBall(next, defaults: defaults)
    XCTAssertEqual(trail.calibration.opticalOnly, false)
    XCTAssertTrue(behind().useFoam)
    XCTAssertEqual(behind().profile, next)
    var round = RoundRecord(.range)
    round.portrait = true
    XCTAssertFalse(behind(round).useFoam)
    round.portraitFoam = foam
    XCTAssertEqual(behind(round).profile, foam)
    behind(round).rememberSetup()
    XCTAssertEqual(Session.liveProfile(defaults: defaults), next)
    let camera = behind()
    camera.useFoam = false
    camera.rememberSetup()
    XCTAssertNil(Session.liveProfile(defaults: defaults))
    XCTAssertEqual(SetupBallPreference.foamProfile(defaults), next)
  }

  @MainActor func testInvalidPortraitPresetCannotEnableFoam() throws {
    let suite = "portrait-setup-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    defaults.set("7 iron", forKey: ClubBag.key)
    let preset = FileManager.default.temporaryDirectory.appending(path: suite)
    defer { try? FileManager.default.removeItem(at: preset) }
    for invalid in [
      PortraitSetup(club: "PW", useFoam: true, profile: PracticeBall(grams: 0)),
      PortraitSetup(club: "unknown", useFoam: true, profile: PracticeBall()),
    ] {
      try JSONEncoder().encode(invalid).write(to: preset)
      let recorder = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults, preset: preset)
      XCTAssertFalse(recorder.useFoam)
      XCTAssertEqual(recorder.club, "7 iron")
    }
  }

  @MainActor func testTeeAdjustmentKeepsZoneAimAndRemembersEachClub() {
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let line = PortraitTargetLine(nearRaw: Pixel(785.5, 269.5), farRaw: Pixel(650, 269.5))
    let box = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
    recorder.setZone(box)
    recorder.selectClub("7 iron")
    recorder.setTeeHeight(12)
    recorder.selectClub("Driver")
    XCTAssertEqual(recorder.teeMM, 35)
    recorder.setTeeHeight(41)
    recorder.selectClub("7 iron")
    XCTAssertEqual(recorder.teeMM, 12)
    recorder.selectClub("Driver")
    XCTAssertEqual(recorder.teeMM, 41)
    recorder.setTeeHeight(103)
    XCTAssertEqual(recorder.teeMM, 41)
    XCTAssertEqual(recorder.zone, box)
    recorder.marks = [Pixel(0.5, 0.5), Pixel(0.6, 0.6)]
    recorder.setTeeHeight(0)
    XCTAssertTrue(recorder.marks.isEmpty)
  }

  @MainActor func testStartWithoutClubThenSwitchInSessionKeepsZoneAndAim() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let suite = "live-club-" + UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let recorder = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults)
    let play = PortraitPlay()
    play.mode = .practice
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "", mount: .portrait,
      capture: portraitCapture, viewpoint: .trailArm, lensCM: 90, teeMM: 0,
      alignment: nil, focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    var zone = PortraitZone.suggested(low: true)
    zone.targetLine = PortraitTargetLine(nearRaw: Pixel(785, 270), farRaw: Pixel(650, 270))
    try play.start(setup, recorder: recorder, zone: zone)
    defer { play.pause(recorder) }
    XCTAssertTrue(recorder.club.isEmpty)
    XCTAssertFalse(play.armed)
    play.rendererFailed = true
    XCTAssertTrue(play.canChangeClub)
    XCTAssertTrue(play.changeClub("7 iron", recorder: recorder))
    play.rendererFailed = false
    XCTAssertEqual(recorder.club, "7 iron")
    play.receive(.clearance(.sampling))
    play.receive(.armed)
    XCTAssertFalse(play.readyToSwing)
    XCTAssertEqual(play.message, "Checking camera height…")
    XCTAssertTrue(play.canPlay)
    play.receive(.clearance(.assumed))
    XCTAssertTrue(play.readyToSwing)
    play.receive(.clearance(.checkHeight))
    XCTAssertFalse(play.readyToSwing)
    XCTAssertTrue(play.armed)
    XCTAssertEqual(play.heightStatus, .checkHeight)
    XCTAssertTrue(play.checkHeight)
    XCTAssertEqual(play.message, "Check camera height")
    XCTAssertTrue(play.canPlay)
    XCTAssertNil(play.estimatedTee)
    play.receive(.clearance(.estimated(14)))
    XCTAssertFalse(play.checkHeight)
    XCTAssertEqual(play.message, "Ready to swing")
    XCTAssertEqual(play.estimatedTee, 14)
    XCTAssertTrue(play.changeClub("Driver", recorder: recorder))
    XCTAssertNil(play.estimatedTee)
    XCTAssertEqual(play.heightStatus, .assumed)
    XCTAssertFalse(play.armed)
    XCTAssertTrue(play.active)
    XCTAssertEqual(play.zone, zone)
    XCTAssertEqual(PortraitSetup.equipment(in: defaults)?.club, "Driver")
    play.receive(.armed)
    XCTAssertTrue(play.changeClub("Driver", recorder: recorder))
    XCTAssertTrue(play.armed)
    play.reviewing = true
    XCTAssertFalse(play.changeClub("PW", recorder: recorder))
    play.reviewing = false
    XCTAssertEqual(recorder.club, "Driver")
  }

  @MainActor func testLiveTeeChangeRearmsWithoutDiscardingFloorAim() throws {
    guard PortraitAnalysis.available else { throw XCTSkip("Optional portrait weights absent.") }
    let recorder = FullSwingRecorder(viewpoint: .trailArm)
    let play = PortraitPlay()
    play.mode = .practice
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: portraitCapture, viewpoint: .trailArm, lensCM: 90, teeMM: 0,
      alignment: nil, focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    let line = PortraitTargetLine(nearRaw: Pixel(785.5, 269.5), farRaw: Pixel(650, 269.5))
    let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
    try play.start(setup, recorder: recorder, zone: zone)
    defer { play.pause(recorder) }
    play.receive(.armed)
    play.changeTee(12, recorder: recorder)
    XCTAssertFalse(play.armed)
    XCTAssertTrue(play.active)
    XCTAssertEqual(play.zone, zone)
    XCTAssertEqual(recorder.selection, PortraitClubSelection("7 iron", teeMM: 12))
    play.receive(.departure(UUID()))
    play.changeTee(8, recorder: recorder)
    XCTAssertEqual(recorder.teeMM, 12)
  }

  #if targetEnvironment(simulator)
    @MainActor func testRegulationRestartsBehindBallGuideAfterImplicitFoamSetup() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      let recorder = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults)
      recorder.useFoam = true
      recorder.prepareCameraFixture(info: portraitCapture, up: V3(-1, 0, 0))
      var failed = StereoTrial()
      failed.captureFailure = "No floor"
      recorder.applyStereo(failed, automatic: true)
      recorder.useFoam = false
      XCTAssertNil(recorder.stereo)
      XCTAssertTrue(recorder.guidingBall)
      recorder.useFoam = true
      XCTAssertFalse(recorder.guidingBall)
      recorder.useFoam = false
      XCTAssertTrue(recorder.guidingBall)
      recorder.useFoam = true
      recorder.applyStereo(failed)
      recorder.useFoam = false
      XCTAssertFalse(recorder.guidingBall)
      XCTAssertEqual(recorder.stereo?.trial.id, failed.id)
    }

    @MainActor func testBallGuideRequiresFreshLockAndCarriesHeightIntoRealShotPath() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      defaults.set(3.5, forKey: PortraitLensHeight.key)
      let recorder = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults)
      let up = V3(-1, 0, 0)
      recorder.prepareCameraFixture(info: portraitCapture, up: up)
      recorder.useFoam = false
      let area = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304)
      recorder.setZone(area)
      XCTAssertTrue(recorder.canCalibrateBall)
      recorder.beginBallCalibration()
      XCTAssertTrue(recorder.guidingBall)
      XCTAssertFalse(recorder.canStart(.range))
      recorder.feedBallFixture(area.center, time: ProcessInfo.processInfo.systemUptime - 1)
      recorder.confirmBallCalibration()
      XCTAssertFalse(recorder.ballCalibrated)
      XCTAssertTrue(recorder.guidingBall)
      recorder.feedBallFixture(area.center, time: ProcessInfo.processInfo.systemUptime)
      XCTAssertEqual(recorder.ballProgress, 6)
      recorder.setZone(.suggested(low: true))
      XCTAssertNil(recorder.ballEstimate)
      recorder.setZone(area)
      recorder.feedBallFixture(area.center, time: ProcessInfo.processInfo.systemUptime)
      recorder.confirmBallCalibration()
      XCTAssertFalse(recorder.guidingBall)
      XCTAssertTrue(recorder.ballCalibrated)
      XCTAssertTrue(recorder.markingLine)
      XCTAssertEqual(try XCTUnwrap(recorder.lensReference), 0.9144, accuracy: 0.00001)
      XCTAssertEqual(defaults.double(forKey: PortraitLensHeight.key), 3.5)
      recorder.markFloor(Pixel(785, 270))
      recorder.markFloor(Pixel(650, 270))
      var zone = area
      zone.targetLine = try XCTUnwrap(recorder.zone?.targetLine)
      let setup = recorder.sessionSetup(portraitCapture, id: UUID(), mode: .range)
      let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0,
        zone: zone, lensReference: recorder.lensReference) { _ in }
      defer { monitor.stop() }
      let clip = monitor.makeClip(ball: zone.center, up: up, info: portraitCapture, date: Date())
      let saved = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(clip))
      let mount = try XCTUnwrap(saved.capture.stereo)
      XCTAssertTrue(mount.trial.isBall)
      XCTAssertNotNil(SwingSpace.verified(mount)?.forward)
      recorder.useFoam = true
      XCTAssertFalse(recorder.ballCalibrated)
      XCTAssertFalse(recorder.canCalibrateBall)
      XCTAssertEqual(recorder.heightFeet, 3.5)
      XCTAssertNotNil(SwingSpace.verified(mount))
      let only = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults, recordOnly: true)
      only.prepareCameraFixture(info: portraitCapture, up: up)
      XCTAssertFalse(only.canCalibrateBall)
    }

    @MainActor func testVerifiedARCalibratesBehindAndFreezesEachShot() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      defaults.set(3.5, forKey: PortraitLensHeight.key)
      let scan = MatScanSnapshot.example(position: .behind)
      let camera = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults, scan: scan)
      let up = V3(-1, 0, 0)
      camera.prepareCameraFixture(info: portraitCapture, up: up)
      XCTAssertEqual(camera.lensHeight?.feet, 3.5)
      let trial = StereoTrial.arExample(position: .behind)
      camera.applyStereo(trial)
      let setup = camera.sessionSetup(portraitCapture, id: UUID(), mode: .range)
      let mount = try XCTUnwrap(setup.capture.stereo)
      XCTAssertTrue(mount.trial.isAR)
      XCTAssertEqual(mount.trial.recordOnly, false)
      XCTAssertEqual(try XCTUnwrap(mount.heightMeters), scan.heightMeters, accuracy: 0.0001)
      XCTAssertEqual(setup.lensCM, 91)
      XCTAssertEqual(setup.focalPixels, try XCTUnwrap(mount.focalPixels))
      XCTAssertEqual(setup.capture.groundScan, scan.features(up: up))
      XCTAssertEqual(defaults.double(forKey: PortraitLensHeight.key), 3.5)

      let line = PortraitTargetLine(nearRaw: Pixel(785, 270), farRaw: Pixel(650, 270))
      let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304, targetLine: line)
      let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0,
        zone: zone, lensReference: camera.lensReference) { _ in }
      defer { monitor.stop() }
      let clip = monitor.makeClip(ball: zone.center, up: up, info: portraitCapture, date: Date())
      let saved = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(clip))
      let shot = try XCTUnwrap(saved.capture.stereo)
      XCTAssertEqual(shot.trial.id, trial.id)
      XCTAssertEqual(saved.capture.groundScan, setup.capture.groundScan)
      XCTAssertNotNil(SwingSpace.verified(shot)?.forward)
      let moved = monitor.makeClip(ball: zone.center, up: V3(-0.8, 0, -0.6), info: portraitCapture, date: Date())
      XCTAssertNil(moved.capture.stereo?.heightMeters)
      XCTAssertNil(moved.capture.groundScan)
      XCTAssertTrue(moved.mountChanged)
      camera.enterHeight("3.25")
      XCTAssertNil(camera.stereo?.heightMeters)
      XCTAssertEqual(camera.lensHeight?.feet, 3.25)
      XCTAssertNotNil(SwingSpace.verified(shot))
    }

    @MainActor func testARRecordOnlyRetainsBothScanAndVerifiedMountAcrossPositions() throws {
      let views: [(FullSwingViewpoint, StereoCalibration.Position)] = [
        (.trailArm, .behind), (.rear, .trail), (.lead, .lead),
      ]
      for (view, position) in views {
        let scan = MatScanSnapshot.example(position: view.position.scanPosition)
        let camera = FullSwingRecorder(viewpoint: view, recordOnly: true, scan: scan)
        let up = scan.sensorUp
        camera.prepareCameraFixture(info: portraitCapture, up: up)
        var trial = StereoTrial.arExample(position: position)
        trial.recordOnly = true
        camera.applyStereo(trial)
        let clip = try XCTUnwrap(camera.collectionClip(quick: true))
        let mount = try XCTUnwrap(clip.capture.stereo)
        XCTAssertEqual(try XCTUnwrap(mount.heightMeters), scan.heightMeters, accuracy: 0.0001)
        XCTAssertEqual(mount.position, position)
        XCTAssertEqual(mount.trial.recordOnly, true)
        XCTAssertEqual(clip.capture.groundScan, scan.features(up: up))
        XCTAssertEqual(clip.continuous?.stereoTrial?.id, trial.id)
        XCTAssertNil(mount.address)
        camera.stop()
        XCTAssertNil(camera.groundScan)
        XCTAssertNil(camera.stereo)
      }
    }

    @MainActor func testRejectedARDoesNotReplaceManualHeightOrReactivateAfterSkip() throws {
      let suite = UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      defaults.set(3.5, forKey: PortraitLensHeight.key)
      let camera = FullSwingRecorder(viewpoint: .trailArm, defaults: defaults,
        scan: .example(position: .behind))
      camera.prepareCameraFixture(info: portraitCapture, up: V3(-1, 0, 0))
      var rejected = StereoTrial.arExample(position: .behind)
      rejected.highSpeedFailure = "Main framing changed."
      camera.applyStereo(rejected)
      let clip = camera.sessionSetup(portraitCapture, id: UUID(), mode: .range)
      XCTAssertNotNil(clip.capture.groundScan)
      XCTAssertEqual(clip.capture.stereo?.trial.id, rejected.id)
      XCTAssertNil(clip.capture.stereo?.heightMeters)
      XCTAssertEqual(camera.lensHeight?.feet, 3.5)
      camera.acceptScan(nil)
      camera.applyStereo(.arExample(position: .behind))
      XCTAssertNil(camera.stereo?.heightMeters)
      XCTAssertNil(camera.groundScan)
      XCTAssertEqual(camera.lensHeight?.feet, 3.5)
    }

    @MainActor func testGroundScanFollowsTheTakeWithoutChangingCalibration() throws {
      let scan = MatScanSnapshot.example(position: .behind)
      let camera = FullSwingRecorder(viewpoint: .trailArm, recordOnly: true, scan: scan)
      camera.prepareRecordingFixture()
      func snapshot() -> FullSwingClip {
        camera.sessionSetup(portraitCapture, id: UUID(), mode: .range)
      }
      let setup = snapshot()
      let values = try XCTUnwrap(setup.capture.groundScan)
      XCTAssertEqual(try XCTUnwrap(values["scanHeightM"]), 0.9144, accuracy: 0.0001)
      let demo = try XCTUnwrap(camera.info)
      XCTAssertNil(camera.sessionSetup(demo, id: UUID(), mode: .range).capture.groundScan)
      let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0,
        zone: .suggested(low: false)) { _ in }
      defer { monitor.stop() }
      func take(_ up: V3) -> FullSwingClip {
        monitor.makeClip(ball: nil, up: up, info: portraitCapture, date: Date())
      }
      let data = try JSONEncoder().encode(take(V3(-1, 0, 0)))
      var saved = try JSONDecoder().decode(FullSwingClip.self, from: data)
      XCTAssertEqual(saved.capture.groundScan, values)
      XCTAssertEqual(saved.lensCM, setup.lensCM)
      XCTAssertNil(take(V3(-0.8, 0, -0.6)).capture.groundScan)
      saved.markMountChange(recording: true, up: V3(-0.8, 0, -0.6))
      XCTAssertNil(saved.capture.groundScan)
      camera.stop()
      XCTAssertNil(snapshot().capture.groundScan)
      XCTAssertEqual(snapshot().lensCM, setup.lensCM)
      camera.acceptScan(.example(position: .lead))
      XCTAssertNil(camera.groundScan)
    }
  #endif

  @MainActor func testKeptVideoHasNoImpactAndCannotConsumeAWatch() throws {
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: portraitCapture, viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil,
      focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    let zone = PortraitZone.suggested(low: false)
    let session = UUID()
    let monitor = try PortraitMonitor(setup: setup, session: session, sequence: 3, zone: zone) { _ in }
    defer { monitor.stop() }
    let manual = monitor.makeClip(ball: nil, up: V3(setup.upRaw), info: setup.capture, date: Date())
    let clip = try JSONDecoder().decode(FullSwingClip.self, from: JSONEncoder().encode(manual))
    XCTAssertTrue(clip.manuallyKept)
    XCTAssertEqual(clip.automatic?.session, session)
    XCTAssertEqual(clip.automatic?.sequence, 4)
    XCTAssertEqual(clip.automatic?.zone, zone)
    XCTAssertNil(clip.automatic?.detectedAt)
    XCTAssertNil(clip.automatic?.ballRaw)
    XCTAssertNil(clip.automatic?.offsetSeconds)
    XCTAssertNil(clip.alignment)
    let play = PortraitPlay()
    play.receive(.armed)
    play.receive(.kept(.success(clip)))
    XCTAssertTrue(play.armed)
    XCTAssertNil(play.missedID)
    XCTAssertNil(play.reservation)
    XCTAssertNil(play.latest)
    XCTAssertEqual(play.lastKept?.id, clip.id)
    XCTAssertEqual(play.count, 1)
    XCTAssertEqual(play.reads, 0)
    let live = monitor.makeClip(
      ball: zone.center, up: V3(setup.upRaw), info: setup.capture, date: Date())
    XCTAssertFalse(live.manuallyKept)
    XCTAssertEqual(live.automatic?.sequence, 5)
    XCTAssertNotNil(live.automatic?.detectedAt)
    play.receive(.departure(live.id))
    play.receive(.kept(.failure(Issue("No space"))))
    XCTAssertNil(play.captureFailure)
    XCTAssertTrue(play.keepStatus?.contains("No space") == true)
    XCTAssertEqual(play.saving, 1)
    XCTAssertEqual(play.count, 1)
  }

  @MainActor func testUprightTimingIsDistinctAndRejectsUnsupportedReadout() {
    let vertical = FullSwingRecorder(viewpoint: .trailArm)
    let horizontal = FullSwingRecorder(viewpoint: .rear)
    let info = portraitCapture
    XCTAssertNotEqual(vertical.timingKey(for: info), horizontal.timingKey(for: info))
    XCTAssertEqual(horizontal.timingKey(for: info), "fullSwing." + info.timingKey)
    XCTAssertTrue(horizontal.acceptsTiming(-0.002, for: info))
    XCTAssertTrue(vertical.acceptsTiming(0.002, for: info))
    XCTAssertFalse(vertical.acceptsTiming(-0.002, for: info))
    XCTAssertFalse(vertical.acceptsTiming(.nan, for: info))
    XCTAssertFalse(vertical.acceptsTiming(0.005, for: info))
  }

  func testPortraitZoneDrawingAndRotation() throws {
    let point = Pixel(0.70, 0.705)
    let tapped = PortraitZone.drawing(from: point, to: point)
    XCTAssertTrue(tapped.contains(FullSwingViewpoint.trailArm.rawPoint(point)))
    XCTAssertEqual(tapped.maxX - tapped.minX + 1, 250)
    XCTAssertEqual(tapped.maxY - tapped.minY + 1, 250)
    XCTAssertEqual(tapped.displayed.midX, point.x, accuracy: 1.0 / 540)
    XCTAssertEqual(tapped.displayed.midY, point.y, accuracy: 1.0 / 960)
    let a = Pixel(0.55, 0.60)
    let b = Pixel(0.85, 0.77)
    let box = PortraitZone.drawing(from: b, to: a)
    XCTAssertEqual(box, PortraitZone.drawing(from: a, to: b))
    XCTAssertEqual(box.displayed.midX, (a.x + b.x) / 2, accuracy: 1.0 / 540)
    XCTAssertEqual(box.displayed.midY, (a.y + b.y) / 2, accuracy: 1.0 / 960)
    XCTAssertEqual(box.displayed.width * 540, 163, accuracy: 1e-6)
    XCTAssertEqual(box.displayed.height * 960, 163, accuracy: 1e-6)
    XCTAssertFalse(box.contains(FullSwingViewpoint.trailArm.rawPoint(Pixel(0.30, 0.65))))
    XCTAssertEqual(
      try JSONDecoder().decode(PortraitZone.self, from: JSONEncoder().encode(box)), box)
  }

  func testPortraitZoneUsesImagePixelsAndKeepsFullSizeAtEdges() {
    for (start, end, side) in [
      (Pixel(0, 0), Pixel(0, 0), 250),
      (Pixel(1, 1), Pixel(1, 1), 250),
      (Pixel(-1, 2), Pixel(-1, 2), 250),
      (Pixel(0.50, 0.50), Pixel(0.55, 0.50), 80),
      (Pixel(0.10, 0.70), Pixel(0.60, 0.70), 270),
      (Pixel(0.95, 0.50), Pixel(0.95, 0.80), 288),
      (Pixel(0, 0), Pixel(1, 1), 320),
    ] {
      let zone = PortraitZone.drawing(from: start, to: end)
      XCTAssertTrue(zone.valid)
      XCTAssertEqual(zone, PortraitZone.drawing(from: end, to: start))
      XCTAssertEqual(zone.maxX - zone.minX + 1, side)
      XCTAssertEqual(zone.maxY - zone.minY + 1, side)
      XCTAssertGreaterThanOrEqual(zone.minX, 20)
      XCTAssertGreaterThanOrEqual(zone.minY, 20)
      XCTAssertLessThan(zone.maxX, 940)
      XCTAssertLessThan(zone.maxY, 520)
    }
  }

  func testPortraitZoneKeepsLegacyRectanglesAndRejectsOversizeInput() throws {
    let old = Data(#"{"minX":580,"maxX":829,"minY":55,"maxY":130}"#.utf8)
    let zone = try JSONDecoder().decode(PortraitZone.self, from: old)
    XCTAssertTrue(zone.valid)
    XCTAssertEqual(zone.displayed.width * 540, 76, accuracy: 1e-6)
    XCTAssertEqual(zone.displayed.height * 960, 250, accuracy: 1e-6)
    XCTAssertFalse(PortraitZone(minX: 580, maxX: 830, minY: 55, maxY: 130).valid)
    XCTAssertFalse(PortraitZone(minX: 580, maxX: 900, minY: 55, maxY: 375).valid)
    XCTAssertFalse(PortraitZone(minX: 0, maxX: 90, minY: 10, maxY: 220).valid)
  }

  func testPhysicalMountAndPreviewAxes() {
    XCTAssertEqual(FullSwingMount(up: V3(-0.99, 0.10, 0)), .portrait)
    XCTAssertEqual(FullSwingMount(up: V3(0.12, 0.97, -0.16)), .landscape)
    XCTAssertNil(FullSwingMount(up: .zero))
    XCTAssertNil(FullSwingMount(up: V3(0, -1, 0)))
    XCTAssertNil(FullSwingMount(up: V3(-0.71, 0.71, 0)))
    let raw = CGRect(x: 0, y: 0, width: 1920, height: 1080)
    let turn = FullSwingMount.portrait.transform(height: 1080)
    XCTAssertEqual(raw.applying(turn), CGRect(x: 0, y: 0, width: 1080, height: 1920))
    XCTAssertEqual(CGPoint(x: 100, y: 300).applying(turn), CGPoint(x: 780, y: 100))
    XCTAssertEqual(FullSwingMount.landscape.transform(height: 1080), .identity)
  }

  func testActualCadenceCountsMissingIntervals() throws {
    let clock = try FullSwingClock(
      times: [1, 1 + 1.0 / 240, 1 + 3.0 / 240, 1 + 4.0 / 240], requestedFPS: 240)
    XCTAssertEqual(clock.measuredFPS, 180, accuracy: 0.001)
    XCTAssertEqual(clock.seconds.first, 0)
    XCTAssertEqual(clock.gapCount, 1)
    XCTAssertThrowsError(try FullSwingClock(times: [1], requestedFPS: 240))
    XCTAssertThrowsError(try FullSwingClock(times: [0, 0], requestedFPS: 240))
    XCTAssertThrowsError(try FullSwingClock(times: [1, 0.95], requestedFPS: 240))
  }

  // One dropped frame makes it possible to compare the sidecar with the movie clock.
  private func syntheticSamples(_ capture: CaptureInfo, start: Int64 = 0) throws -> [CMSampleBuffer] {
    var pixel: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(
        nil, capture.width, capture.height, kCVPixelFormatType_32BGRA,
        [kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any]] as CFDictionary, &pixel),
      kCVReturnSuccess)
    let frame = try XCTUnwrap(pixel)
    guard CVPixelBufferLockBaseAddress(frame, []) == kCVReturnSuccess else {
      throw Issue("Could not lock synthetic frame.")
    }
    do {
      defer { CVPixelBufferUnlockBaseAddress(frame, []) }
      let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddress(frame))
      memset(bytes, 255, CVPixelBufferGetBytesPerRow(frame) * capture.height)
    }
    var format: CMVideoFormatDescription?
    XCTAssertEqual(
      CMVideoFormatDescriptionCreateForImageBuffer(
        allocator: nil, imageBuffer: frame, formatDescriptionOut: &format), noErr)
    let scale = CMTimeScale(capture.fps)
    return try [0, 1, 2, 4, 5].map { tick in
      var sample: CMSampleBuffer?
      var time = CMSampleTimingInfo(
        duration: CMTime(value: 1, timescale: scale),
        presentationTimeStamp: CMTime(value: start + Int64(tick), timescale: scale),
        decodeTimeStamp: .invalid)
      XCTAssertEqual(
        CMSampleBufferCreateReadyWithImageBuffer(
          allocator: nil, imageBuffer: frame,
          formatDescription: try XCTUnwrap(format), sampleTiming: &time, sampleBufferOut: &sample),
        noErr)
      return try XCTUnwrap(sample)
    }
  }

  #if targetEnvironment(simulator)
    @MainActor func testContinuousRecordingReopensInClipsForEveryPosition() async throws {
      let suite = "video-writer-" + UUID().uuidString
      let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
      defer { defaults.removePersistentDomain(forName: suite) }
      for position in [PhonePosition.behind, .trail, .lead] {
        let owner = UUID()
        defer { try? FileManager.default.removeItem(at: Store.library(for: owner)) }
        let recorder = FullSwingRecorder(
          viewpoint: FullSwingViewpoint(position: position), golferID: owner,
          defaults: defaults, recordOnly: true)
        recorder.prepareRecordingFixture()
        var clip = try XCTUnwrap(recorder.collectionClip(quick: true))
        try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
        try clip.write()

        // Drive the continuous writer from synthetic sensor timestamps. Only
        // the final progress callback has the complete count for a short take.
        let completed = expectation(description: "Finalized \(position) movie and metadata")
        let recording = try Camera.Recording(
          url: clip.movie, format: clip.capture, mount: clip.mount,
          progress: { clip.continuous?.timing = $0 }
        ) { error in
          XCTAssertNil(error)
          do { try clip.write() } catch { XCTFail(error.localizedDescription) }
          completed.fulfill()
        }
        let up = position == .behind ? V3(-1, 0, 0) : V3(0, 0.8, -0.6)
        for sample in try syntheticSamples(clip.capture, start: 24000) {
          for _ in 0..<200 where !recording.input.isReadyForMoreMediaData {
            try await Task.sleep(for: .milliseconds(5))
          }
          XCTAssertTrue(recording.append(sample, up: up, motionTimestamp: 500))
        }
        recording.input.markAsFinished()
        await recording.writer.finishWriting()
        XCTAssertEqual(recording.writer.status, .completed, recording.writer.error?.localizedDescription ?? "")
        recording.complete(recording.writer.error?.localizedDescription)
        await fulfillment(of: [completed], timeout: 5)

        let saved = try XCTUnwrap(FullSwingClip.recent(for: owner).first)
        XCTAssertEqual(saved.id, clip.id)
        XCTAssertEqual(saved.viewpoint?.position, position)
        XCTAssertEqual(saved.mount, position == .behind ? .portrait : .landscape)
        XCTAssertNil(saved.continuous?.zone)
        XCTAssertNil(saved.continuous?.lensFeet)
        XCTAssertNil(saved.automatic)
        XCTAssertNil(saved.clock)
        let timing = try XCTUnwrap(saved.continuous?.timing)
        let clock = try await FullSwingClock.read(saved.movie, mount: saved.mount, capture: saved.capture)
        XCTAssertEqual(timing.frames, 5)
        XCTAssertEqual(timing.frames, clock.seconds.count)
        XCTAssertEqual(timing.gaps, 1)
        XCTAssertEqual(timing.gaps, clock.gapCount)
        XCTAssertEqual(timing.seconds, try XCTUnwrap(clock.seconds.last), accuracy: 0.0001)
        let poses = try XCTUnwrap(timing.poseSamples)
        XCTAssertEqual(poses.map(\.upRaw), [up, up])
        XCTAssertEqual(poses.map(\.seconds), [0, timing.seconds])

        let asset = AVURLAsset(url: saved.movie)
        let playable = try await asset.load(.isPlayable)
        XCTAssertTrue(playable)
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        let (image, _) = try await generator.image(at: .zero)
        XCTAssertEqual(image.width, position == .behind ? 1080 : 1920)
        XCTAssertEqual(image.height, position == .behind ? 1920 : 1080)
      }
    }
  #endif

  func testCaptureWriterPreservesOrientationAndTimestamps() async throws {
    for mount in [FullSwingMount.portrait, .landscape] {
      let url = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString + ".mov")
      defer { try? FileManager.default.removeItem(at: url) }
      let capture = CaptureInfo(
        fps: 120, width: 320, height: 180, exposure: 0.001, iso: 400, camera: "test", demo: true)
      let r = try Camera.Recording(url: url, format: capture, mount: mount) { _ in }
      r.writer.startSession(atSourceTime: .zero)
      for sample in try syntheticSamples(capture) {
        for _ in 0..<100 where !r.input.isReadyForMoreMediaData {
          try await Task.sleep(for: .milliseconds(5))
        }
        XCTAssertTrue(r.input.append(sample))
      }
      r.input.markAsFinished()
      await r.writer.finishWriting()
      XCTAssertEqual(r.writer.status, .completed, r.writer.error?.localizedDescription ?? "")
      let clock = try await FullSwingClock.read(url, mount: mount, capture: capture)
      XCTAssertEqual(clock.seconds.count, 5)
      XCTAssertEqual(clock.gapCount, 1)
      XCTAssertEqual(clock.measuredFPS, 96, accuracy: 0.01)
    }
  }
  func testTrailArmProjectionAndMountRejection() throws {
    let ball = Pixel(0.5 + 600 * 0.48 / 2.5 / 540, 0.5 + 600 * (0.9 - radius) / 2.5 / 960)
    let target = Pixel(0.5 + 600 * 0.48 / 3.0 / 540, 0.5 + 600 * 0.9 / 3.0 / 960)
    func solve(_ marks: [Pixel], up: V3 = V3(-1, 0, 0)) throws -> FullSwingAlignment {
      try FullSwingAlignment(
        viewpoint: .trailArm, marks: marks, up: up, focal: 600, lensCM: 90, teeMM: 0)
    }
    let fix = try solve([ball, target])
    XCTAssertEqual(fix.angleDegrees, FullSwingViewpoint.trailArm.angle, accuracy: 0.001)
    XCTAssertEqual(fix.radiusMeters, hypot(2.5, 0.48), accuracy: 0.001)
    XCTAssertEqual(fix.targetRaw.y, 173.5, accuracy: 0.001)
    XCTAssertThrowsError(try solve([ball, target], up: V3(0, 1, 0)))
    XCTAssertThrowsError(try solve([ball, ball]))
    XCTAssertThrowsError(try solve([ball, Pixel(0.1, 0.4)]))
    XCTAssertThrowsError(try solve([ball, Pixel(1.01, 0.88)]))
  }

  func testHorizontalGroundProjection() throws {
    let angle = 18.0 * Double.pi / 180
    let depth = 2.5 + 0.6 * cos(angle)
    let ball = Pixel(0.5, 0.5 + 600 * (0.89 - radius - 0.02) / 2.5 / 540)
    let target = Pixel(0.5 + 600 * 0.6 * sin(angle) / depth / 960, 0.5 + 600 * 0.89 / depth / 540)
    let fix = try FullSwingAlignment(
      viewpoint: .rear, marks: [ball, target], up: V3(0, 1, 0),
      focal: 600, lensCM: 89, teeMM: 20)
    XCTAssertEqual(fix.angleDegrees, 18, accuracy: 0.001)
    XCTAssertEqual(fix.radiusMeters, 2.5, accuracy: 0.001)
  }
}

extension FullSwingTests {
  func testReplacementBallKeepsGroundAimWithPitchAndTee() throws {
    let pitch = 3.0 * Double.pi / 180
    let up = V3(-cos(pitch), 0, -sin(pitch))
    let f = 680.0
    func raw(_ across: Double, _ depth: Double, _ level: Double) -> Pixel {
      let drop = 0.9 - level
      let scale = f / (depth * cos(pitch) + drop * sin(pitch))
      return Pixel(
        479.5 + scale * (drop * cos(pitch) - depth * sin(pitch)), 269.5 + scale * across)
    }
    func display(_ p: Pixel) -> Pixel { Pixel(1 - (p.y + 0.5) / 540, (p.x + 0.5) / 960) }
    for tee in [0, 35] {
      let level = radius + Double(tee) / 1000
      let original = try FullSwingAlignment(
        viewpoint: .trailArm,
        marks: [display(raw(0.48, 2.5, level)), display(raw(0.49, 3.1, 0))],
        up: up, focal: f, lensCM: 90, teeMM: tee)
      let replacement = raw(0.505, 2.46, level)
      let shifted = try original.translatedBall(
        to: replacement, up: up, focal: f, lensCM: 90, teeMM: tee)
      XCTAssertEqual(shifted.ballRaw.distance(replacement), 0, accuracy: 1e-8)
      XCTAssertEqual(shifted.targetRaw.distance(raw(0.515, 3.06, 0)), 0, accuracy: 1e-8)
      for invalid in [Pixel(20, 280), Pixel(700, -2), Pixel(.nan, 280)] {
        XCTAssertThrowsError(
          try original.translatedBall(to: invalid, up: up, focal: f, lensCM: 90, teeMM: tee))
      }
    }
  }
}
