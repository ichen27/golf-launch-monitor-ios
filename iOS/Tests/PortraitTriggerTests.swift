import AVFoundation
import CoreGraphics
import CoreVideo
import XCTest

@testable import SwingScope

final class PortraitTriggerTests: XCTestCase {
  private let mark = Pixel(678, 142)
  private let zone = PortraitZone(minX: 580, maxX: 829, minY: 55, maxY: 304)

  // Paint a uniform mat and a local feature in the half-scale sensor grid.
  // The camera delivers native pixels before portrait display rotation.
  private func frame(
    ball: Pixel? = nil, mat: UInt8 = 65, line: Bool = false, radius: Double = 5.5,
    color: UInt32 = 0xd7d7d7
  ) throws -> CVPixelBuffer {
    var raw: CVPixelBuffer?
    XCTAssertEqual(
      CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA, nil, &raw),
      kCVReturnSuccess)
    let image = try XCTUnwrap(raw)
    XCTAssertEqual(CVPixelBufferLockBaseAddress(image, []), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(image, []) }
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(image)).assumingMemoryBound(
      to: UInt32.self)
    let stride = CVPixelBufferGetBytesPerRow(image) / 4
    base.initialize(repeating: 0xff00_0000 + UInt32(mat) * 0x010101, count: stride * 1080)
    let x0 = Int((ball ?? mark).x) * 2
    let y0 = Int((ball ?? mark).y) * 2
    for y in (y0 - 40)..<(y0 + 40) {
      for x in (x0 - 20)..<(x0 + 20) {
        let p = Pixel((Double(x) - 0.5) / 2, (Double(y) - 0.5) / 2)
        let feature =
          (ball.map { p.distance($0) < radius } ?? false) || (line && abs(p.x - mark.x) < 2)
        base[y * stride + x] = 0xff00_0000 | (feature ? color : UInt32(mat) * 0x010101)
      }
    }
    return image
  }

  private func preview(_ pixel: CVPixelBuffer) throws -> CGImage {
    XCTAssertEqual(CVPixelBufferLockBaseAddress(pixel, .readOnly), kCVReturnSuccess)
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    let bytes = try XCTUnwrap(CVPixelBufferGetBaseAddress(pixel))
    let context = try XCTUnwrap(
      CGContext(
        data: bytes, width: 1920, height: 1080,
        bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(pixel),
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
          | CGBitmapInfo.byteOrder32Little.rawValue))
    return try XCTUnwrap(context.makeImage())
  }

  func testPortraitPreviewSnapCorrectsBothDisplayedAxes() throws {
    let raw = try frame(ball: mark)
    let image = try preview(raw)
    let tap = Pixel(1 - (mark.y + 6.5) / 540, (mark.x - 4.5) / 960)
    let result = try XCTUnwrap(PortraitTrigger.snappedBall(in: image, near: tap))
    XCTAssertEqual(result.x, 1 - (mark.y + 0.5) / 540, accuracy: 1.5 / 540)
    XCTAssertEqual(result.y, (mark.x + 0.5) / 960, accuracy: 1.5 / 960)
    let flat = try frame(mat: 190)
    XCTAssertNil(PortraitTrigger.snappedBall(in: try preview(flat), near: tap))
    XCTAssertNil(PortraitTrigger.snappedBall(in: image, near: Pixel(0, 1)))
    XCTAssertNil(PortraitTrigger.snappedBall(in: image, near: Pixel(.nan, 0.5)))
  }

  private func observe(_ trigger: PortraitTrigger, _ frame: CVPixelBuffer, _ range: Range<Int>)
    -> [PortraitTrigger.State]
  {
    range.map { trigger.observe(frame, at: Double($0) / 240) }
  }

  func testPlacementCheckRequiresStableVisibleBallAndFreshLockAfterStart() throws {
    let setup = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark)
    let mat = try frame()
    for i in 0..<80 {
      XCTAssertEqual(setup.preview(mat, at: Double(i) / 240), .searching)
    }
    XCTAssertEqual(setup.preview(ball, at: 80.0 / 240), .searching)
    for i in 81..<160 { _ = setup.preview(ball, at: Double(i) / 240) }
    XCTAssertEqual(setup.preview(ball, at: 160.0 / 240), .found(mark))
    XCTAssertEqual(setup.preview(mat, at: 161.0 / 240), .searching)
    XCTAssertNil(setup.impactTime)
    let capture = try PortraitTrigger(zone: zone)
    XCTAssertEqual(capture.observe(ball, at: 162.0 / 240), .searching)
    XCTAssertNil(capture.center)
  }

  func testColoredPlacementChecksFoamContrastAndZoneBeforeStart() throws {
    let mat = try frame(mat: 45)
    let disk = try frame(ball: mark, mat: 45, color: 0xe64618)
    let resting = try PortraitTrigger(zone: zone, foam: true)
    let shifted = try PortraitTrigger(
      zone: PortraitZone(minX: 700, maxX: 799, minY: 100, maxY: 199), foam: true)
    for i in 0..<80 {
      let time = Double(i) / 240
      _ = resting.preview(disk, at: time)
      XCTAssertEqual(shifted.preview(disk, at: time), .searching)
    }
    let center = try XCTUnwrap(resting.preview(disk, at: 80.0 / 240).center)
    XCTAssertLessThanOrEqual(center.distance(mark), 2)
    XCTAssertEqual(resting.preview(mat, at: 81.0 / 240), .searching)
    XCTAssertNil(resting.center)
    XCTAssertEqual(resting.preview(disk, at: 82.0 / 240), .searching)
    let moved = Pixel(754, 179)
    let next = try frame(ball: moved, mat: 45, color: 0xe64618)
    for i in 83..<165 { _ = resting.preview(next, at: Double(i) / 240) }
    let replaced = try XCTUnwrap(resting.preview(next, at: 165.0 / 240).center)
    XCTAssertLessThanOrEqual(replaced.distance(moved), 2)

    let faint = try frame(ball: mark, mat: 200)
    let contrast = try PortraitTrigger(zone: zone, foam: true)
    for i in 0..<80 { _ = contrast.preview(faint, at: Double(i) / 240) }
    XCTAssertEqual(contrast.preview(faint, at: 80.0 / 240), .lowContrast)
  }

  func testZoneRequiresBallCenterInsideAllFourEdges() throws {
    XCTAssertThrowsError(
      try PortraitTrigger(zone: PortraitZone(minX: 19, maxX: 70, minY: 25, maxY: 50)))
    for point in [Pixel(579, 130), Pixel(830, 131), Pixel(685, 54), Pixel(683, 305)] {
      let trigger = try PortraitTrigger(zone: zone)
      XCTAssertTrue(
        observe(trigger, try frame(ball: point), 0..<90).allSatisfy { $0 == .searching })
      XCTAssertNil(trigger.center)
    }
    for point in [Pixel(580, 55), Pixel(829, 304)] {
      let trigger = try PortraitTrigger(zone: zone)
      XCTAssertEqual(observe(trigger, try frame(ball: point), 0..<90).last, .armed)
      XCTAssertEqual(trigger.center, point)
    }
  }

  func testZoneReacquiresSmallAndLargeBallsAcrossDepth() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let empty = try frame()
    var t = 0
    for (spot, radius) in [
      (Pixel(583, 58), 3.0), (Pixel(822, 298), 8.5),
      (Pixel(821, 63), 7.5), (Pixel(591, 294), 3.5),
    ] {
      let ball = try frame(ball: spot, radius: radius)
      let ready = observe(trigger, ball, t..<(t + 80))
      XCTAssertFalse(ready.prefix(35).contains(.armed))
      XCTAssertEqual(ready.last, .armed)
      XCTAssertLessThanOrEqual(try XCTUnwrap(trigger.center).distance(spot), 1.5)
      let cleared = observe(trigger, empty, (t + 80)..<(t + 145))
      XCTAssertEqual(cleared.filter { $0 == .departed }.count, 1)
      t += 145
    }
  }

  func testZoneFindsLowContrastBallOnBrightMat() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark, mat: 190)
    XCTAssertEqual(observe(trigger, ball, 0..<85).last, .armed)
    XCTAssertLessThanOrEqual(try XCTUnwrap(trigger.center).distance(mark), 1.5)
    XCTAssertEqual(
      observe(trigger, try frame(mat: 190), 85..<155).filter { $0 == .departed }.count, 1)
  }

  func testZoneChecksMatColorBeforeAcceptingDeparture() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark)
    let empty = try frame()
    let covered = try frame()
    XCTAssertEqual(CVPixelBufferLockBaseAddress(covered, []), kCVReturnSuccess)
    let base = try XCTUnwrap(CVPixelBufferGetBaseAddress(covered)).assumingMemoryBound(
      to: UInt32.self)
    // Luminance is still 65, but the surrounding mat has been covered.
    base.initialize(repeating: 0xff8c_2800, count: CVPixelBufferGetBytesPerRow(covered) / 4 * 1080)
    CVPixelBufferUnlockBaseAddress(covered, [])
    XCTAssertEqual(observe(trigger, ball, 0..<90).last, .armed)
    XCTAssertFalse(observe(trigger, covered, 90..<180).contains(.departed))
    XCTAssertEqual(observe(trigger, ball, 180..<270).last, .armed)
    XCTAssertEqual(observe(trigger, empty, 270..<330).filter { $0 == .departed }.count, 1)
  }

  func testZoneDoesNotLockPinpointsOrBrightPatches() throws {
    for radius in [1.5, 13.0] {
      let trigger = try PortraitTrigger(zone: zone)
      let highlight = try frame(ball: mark, radius: radius)
      XCTAssertTrue(observe(trigger, highlight, 0..<90).allSatisfy { $0 == .searching })
    }
  }

  func testZoneRearmsAcrossPositionsAndIgnoresRepositioning() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let mat = try frame()
    let a = Pixel(603, 70)
    let b = Pixel(810, 282)
    let first = try frame(ball: a)
    let second = try frame(ball: b)
    XCTAssertTrue(observe(trigger, mat, 0..<80).allSatisfy { $0 == .searching })
    XCTAssertTrue(observe(trigger, try frame(line: true), 80..<160).allSatisfy { $0 == .searching })
    XCTAssertEqual(observe(trigger, first, 160..<240).last, .armed)
    XCTAssertEqual(trigger.center, a)
    let moved = observe(trigger, second, 240..<360)
    XCTAssertFalse(moved.contains(.departed))
    XCTAssertEqual(moved.last, .armed)
    XCTAssertEqual(trigger.center, b)
    XCTAssertEqual(observe(trigger, mat, 360..<420).filter { $0 == .departed }.count, 1)
    XCTAssertEqual(observe(trigger, first, 420..<500).last, .armed)
    XCTAssertEqual(trigger.center, a)
    XCTAssertEqual(observe(trigger, mat, 500..<560).filter { $0 == .departed }.count, 1)
  }

  func testPortraitHeightUsesBallSizeAndRejectsUnstableOrImpossibleClearance() throws {
    let up = V3(-1, 0, 0)
    let image = try preview(frame(ball: mark))
    let drop = try XCTUnwrap(BallSilhouette.portraitDrop(image, at: mark, up: up, focal: 680, foam: nil))
    XCTAssertEqual(drop, 0.79, accuracy: 0.04)
    var foam = PracticeBall()
    foam.diameterMM = 40
    let orange = try preview(frame(ball: mark, color: 0xff8120))
    let colored = try XCTUnwrap(BallSilhouette.portraitDrop(orange, at: mark, up: up, focal: 680, foam: foam))
    XCTAssertEqual(colored, drop * 40 / 42.67, accuracy: 0.003)
    XCTAssertNil(BallSilhouette.portraitDrop(try preview(frame()), at: mark, up: up, focal: 680, foam: nil))
    var samples = PortraitHeightSamples()
    XCTAssertNil(samples.add(0.82))
    XCTAssertNil(samples.add(0.88))
    XCTAssertNil(samples.add(0.90))
    XCTAssertNil(samples.add(nil))
    XCTAssertNil(samples.add(0.90))
    XCTAssertNil(samples.add(0.901))
    XCTAssertEqual(samples.add(0.899), 0.90)
    XCTAssertEqual(PortraitHeightSamples.clearance(lens: 0.9, drop: 0.865), 35)
    XCTAssertEqual(PortraitHeightSamples.clearance(lens: 0.9, drop: 0.798), 102)
    XCTAssertNil(PortraitHeightSamples.clearance(lens: 0.9, drop: .nan))
    XCTAssertEqual(PortraitHeightSamples.clearance(lens: 0.9, drop: 0.904), 0)
    XCTAssertNil(PortraitHeightSamples.clearance(lens: 0.9, drop: 0.92))
    XCTAssertNil(PortraitHeightSamples.clearance(lens: 0.9, drop: 0.70))
  }

  func testHeightBelongsToOneLockAndClubIsChosenInSession() throws {
    let up = V3(-1, 0, 0)
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "", mount: .portrait,
      capture: CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Synthetic test", demo: false),
      viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil,
      focalPixels: 1360, upRaw: [-1,0,0], configuredReadoutSeconds: nil)
    var guidance = [PortraitHeightSamples.Status]()
    let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0, zone: zone,
      lensReference: 0.9) { event in
        if case .clearance(let status) = event { guidance.append(status) }
      }
    defer { monitor.stop() }
    let ball = try frame(ball: mark)
    var n = 0
    func observe() -> PortraitTrigger.State {
      defer { n += 1 }
      return monitor.observeBall(ball, at: Double(n) / 240)
    }
    for _ in 0..<90 { XCTAssertEqual(observe(), .searching) }
    monitor.setClub(PortraitClubSelection("7 iron"))
    for _ in 0..<90 { _ = observe() }
    XCTAssertEqual(guidance, [.sampling])
    let (_, id) = try XCTUnwrap(monitor.heightProbe(up: up))
    for _ in 0..<3 { monitor.acceptDrop(0.875, lockID: id) }
    XCTAssertEqual(guidance.last, .estimated(25))
    let shot = monitor.makeClip(ball: mark, up: up, info: setup.capture, date: Date())
    XCTAssertEqual(shot.club, "7 iron")
    XCTAssertEqual(shot.teeMM, 25)
    XCTAssertEqual(shot.automatic?.estimatedTee, true)
    XCTAssertEqual(try PortraitGeometry(shot).teeMM, 25)
    var accepted = 0
    for _ in 0..<11 {
      if let (_, newID) = monitor.heightProbe(up: up) {
        XCTAssertEqual(newID, id)
        monitor.acceptDrop(0.73, lockID: newID)
        accepted += 1
      }
    }
    XCTAssertEqual(accepted, 6)
    XCTAssertNotNil(monitor.heightProbe(up: up))
    XCTAssertEqual(guidance.last, .checkHeight)
    let rechecked = monitor.makeClip(ball: mark, up: up, info: setup.capture, date: Date())
    XCTAssertEqual(rechecked.teeMM, 0)
    XCTAssertEqual(rechecked.automatic?.estimatedTee, false)
    XCTAssertEqual(rechecked.lensCM, 90)
    XCTAssertEqual(shot.teeMM, 25)
    monitor.setClub(PortraitClubSelection("Driver"))
    for _ in 0..<90 { _ = observe() }
    for _ in 0..<3 { monitor.acceptDrop(0.875, lockID: id) }
    let fallback = monitor.makeClip(ball: mark, up: up, info: setup.capture, date: Date())
    XCTAssertEqual(fallback.club, "Driver")
    XCTAssertEqual(fallback.teeMM, 35)
    XCTAssertEqual(fallback.automatic?.estimatedTee, false)
    let (_, next) = try XCTUnwrap(monitor.heightProbe(up: up))
    XCTAssertEqual(guidance.last, .sampling)
    monitor.acceptDrop(nil, lockID: next)
    for _ in 0..<120 { XCTAssertEqual(observe(), .armed) }
    XCTAssertEqual(guidance.last, .assumed)
    for _ in 0..<3 { monitor.acceptDrop(0.9, lockID: next) }
    XCTAssertEqual(guidance.last, .estimated(0))
    XCTAssertEqual(monitor.makeClip(ball: mark, up: up, info: setup.capture, date: Date()).teeMM, 0)
  }

  func testZoneClubChangesReacquireAndSnapshotTheCorrectTee() throws {
    let session = UUID()
    let pitch = Double.pi / 60
    let up = V3(-cos(pitch), 0, -sin(pitch))
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: CaptureInfo(
        fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Synthetic test", demo: false),
      viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil,
      focalPixels: 1354.5454, upRaw: [up.x, up.y, up.z], configuredReadoutSeconds: 0.002)
    var measured = zone
    let line = PortraitTargetLine(nearRaw: Pixel(735, 260), farRaw: Pixel(604, 239))
    measured.targetLine = line
    let monitor = try PortraitMonitor(setup: setup, session: session, sequence: 3, zone: measured) {
      _ in
    }
    defer { monitor.stop() }
    let ball = try frame(ball: mark)
    let mat = try frame()
    var n = 0
    func observe(_ image: CVPixelBuffer) -> PortraitTrigger.State {
      defer { n += 1 }
      return monitor.observeBall(image, at: Double(n) / 240)
    }
    for _ in 0..<80 { _ = observe(ball) }
    XCTAssertEqual(observe(ball), .armed)
    let tests = [("Driver", 0), ("3 wood", 8), ("SW 56°", 1), ("4 hybrid", 102), ("Driver", 43)]
    for (index, selection) in tests.enumerated() {
      let (name, height) = selection
      monitor.setClub(PortraitClubSelection(name, teeMM: height))
      // Removing a previous ball after changing clubs must not fire a stroke.
      for _ in 0..<65 { XCTAssertEqual(observe(mat), .searching) }
      for _ in 0..<80 { _ = observe(ball) }
      XCTAssertEqual(observe(ball), .armed)
      let saved = monitor.makeClip(ball: mark, up: up, info: setup.capture, date: Date())
      XCTAssertEqual(saved.club, name)
      XCTAssertEqual(saved.teeMM, height)
      XCTAssertEqual(saved.automatic?.zone?.targetLine, line)
      let expected = try PortraitGeometry.zoneAlignment(
        ballRaw: mark, up: up, focal: setup.focalPixels / 2, lensCM: 90, teeMM: height,
        targetLine: line)
      let alignment = try XCTUnwrap(saved.alignment)
      XCTAssertEqual(alignment.targetRaw.distance(expected.targetRaw), 0, accuracy: 1e-7)
      XCTAssertEqual(saved.automatic?.session, session)
      XCTAssertEqual(saved.automatic?.sequence, 4 + index)
      XCTAssertEqual(try PortraitGeometry(saved).club, PortraitGeometry.clubKey(name) ?? name)
    }
  }

  func testZoneToleratesJitterAndBriefOcclusionWithTransientReflectionAfterImpact() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let first = try frame(ball: mark)
    let second = try frame(ball: Pixel(679, 141), mat: 68)
    for n in 0..<80 {
      let state = trigger.observe((n / 12).isMultiple(of: 2) ? first : second, at: Double(n) / 240)
      if n < 35 { XCTAssertEqual(state, .searching) }
      if n >= 70 { XCTAssertEqual(state, .armed) }
    }
    let mat = try frame()
    XCTAssertTrue(observe(trigger, mat, 80..<96).allSatisfy { $0 == .armed })
    XCTAssertEqual(observe(trigger, first, 96..<150).last, .armed)
    let glare = try frame(ball: Pixel(808, 115))
    XCTAssertFalse(observe(trigger, mat, 150..<180).contains(.departed))
    XCTAssertFalse(observe(trigger, glare, 180..<185).contains(.departed))
    XCTAssertEqual(observe(trigger, mat, 185..<220).filter { $0 == .departed }.count, 1)
  }

  func testConsecutiveSwingsReacquireBallAtNewPosition() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    let mat = try frame()
    for (i, spot) in [Pixel(677, 144), Pixel(683, 138)].enumerated() {
      let t = 240 * i
      XCTAssertTrue(observe(trigger, mat, t..<t + 40).allSatisfy { $0 == .searching })
      let ready = observe(trigger, try frame(ball: spot), t + 40..<t + 130)
      XCTAssertFalse(ready.prefix(35).contains(.armed))
      XCTAssertEqual(ready.last, .armed)
      XCTAssertLessThan(try XCTUnwrap(trigger.center).distance(spot), 2)
      XCTAssertFalse(observe(trigger, mat, t + 130..<t + 155).contains(.departed))
      let confirmation = observe(trigger, mat, t + 155..<t + 175)
      XCTAssertEqual(confirmation.filter { $0 == .departed }.count, 1)
      XCTAssertEqual(confirmation.last, .searching)
      XCTAssertTrue(observe(trigger, mat, t + 175..<t + 240).allSatisfy { $0 == .searching })
    }
  }

  func testOcclusionVetoAndOriginalTimestamp() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    let ball = try frame(ball: mark)
    let mat = try frame()
    XCTAssertEqual(observe(trigger, ball, 0..<100).last, .armed)
    XCTAssertFalse(observe(trigger, mat, 100..<116).contains(.departed))
    XCTAssertEqual(observe(trigger, ball, 116..<160).last, .armed)
    XCTAssertNil(trigger.impactTime)
    for i in 160..<230 {
      if trigger.observe(mat, at: Double(i) / 240) == .departed {
        XCTAssertEqual(try XCTUnwrap(trigger.impactTime), 159.0 / 240, accuracy: 0.00001)
        XCTAssertNotNil(trigger.center)
        return
      }
    }
    XCTFail("No departure after ball returned and was subsequently struck.")
  }

  func testClubCoversJustTheBallWithVisibleMatThenReturns() throws {
    let ball = try frame(ball: mark)
    let mat = try frame()
    // Luma-only checks mistake this warm, dark clubhead for exposed turf.
    let covers = try [UInt32(0x080808), 0x8c2800, 0xe8e8e8].map {
      try frame(ball: mark, radius: 9, color: $0)
    }
    for trigger in [try PortraitTrigger(zone: zone), try PortraitTrigger(ballRaw: mark)] {
      var n = 0
      for cover in covers {
        XCTAssertEqual(observe(trigger, ball, n..<n + 80).last, .armed)
        let original = try XCTUnwrap(trigger.center)
        // Longer than the old 120 ms disappearance test. No cooldown or
        // new acquisition should follow this practice pass.
        let hidden = observe(trigger, cover, n + 80..<n + 124)
        XCTAssertTrue(hidden.allSatisfy { $0 == .armed })
        XCTAssertNil(trigger.impactTime)
        XCTAssertEqual(observe(trigger, ball, n + 124..<n + 130).last, .armed)
        XCTAssertEqual(trigger.center, original)
        let shot = observe(trigger, mat, n + 130..<n + 180)
        XCTAssertEqual(shot.filter { $0 == .departed }.count, 1)
        n += 180
      }
    }
  }

  func testHiddenStrikeTimesTheRevealInsteadOfTheBeginningOfLongCover() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark)
    let club = try frame(ball: mark, radius: 9, color: 0x080808)
    let mat = try frame()
    XCTAssertEqual(observe(trigger, ball, 0..<80).last, .armed)
    XCTAssertFalse(observe(trigger, club, 80..<120).contains(.departed))
    XCTAssertEqual(trigger.center, mark)
    var hits = [Double]()
    for n in 120..<185 {
      if trigger.observe(mat, at: Double(n) / 240) == .departed {
        hits.append(try XCTUnwrap(trigger.impactTime))
        XCTAssertEqual(trigger.coverDuration, 40.0 / 240, accuracy: 1e-6)
        XCTAssertEqual(trigger.center, mark)
      }
    }
    XCTAssertEqual(trigger.coverDuration, 0)
    XCTAssertEqual(hits.count, 1)
    XCTAssertEqual(try XCTUnwrap(hits.first), 119.0 / 240, accuracy: 1e-6)
  }

  func testGlintCannotRewriteTimingAndStaleLocalCoverExpires() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark)
    let mat = try frame()
    let club = try frame(ball: mark, radius: 9, color: 0x080808)
    XCTAssertEqual(observe(trigger, ball, 0..<80).last, .armed)
    _ = observe(trigger, mat, 80..<96)
    _ = observe(trigger, ball, 96..<97)
    for n in 97..<145 {
      if trigger.observe(mat, at: Double(n) / 240) == .departed {
        XCTAssertEqual(try XCTUnwrap(trigger.impactTime), 79.0 / 240, accuracy: 1e-6)
        break
      }
    }
    XCTAssertNotNil(trigger.impactTime)
    XCTAssertEqual(observe(trigger, ball, 145..<235).last, .armed)
    let stale = observe(trigger, club, 235..<335)
    XCTAssertFalse(stale.contains(.departed))
    XCTAssertNil(trigger.center)
    XCTAssertTrue(observe(trigger, mat, 335..<415).allSatisfy { $0 == .searching })
  }

  func testBehindReturnsAndReplacementsCancelReviewButExpiredCoverSignalsOnce() throws {
    let trigger = try PortraitTrigger(zone: zone)
    let ball = try frame(ball: mark)
    let cover = try frame(ball: mark, radius: 9, color: 0x080808)
    let replacement = try frame(ball: Pixel(772, 160))
    let hidden = try frame(mat: 8)
    var expirations = 0
    func feed(_ image: CVPixelBuffer, _ ticks: Range<Int>) {
      for n in ticks {
        XCTAssertNotEqual(trigger.observe(image, at: Double(n) / 240), .departed)
        if trigger.coverExpired { expirations += 1 }
      }
    }
    feed(ball, 0..<80)
    feed(cover, 80..<120)
    XCTAssertTrue(trigger.checkingDeparture)
    feed(ball, 120..<123)
    XCTAssertFalse(trigger.checkingDeparture)
    feed(replacement, 123..<250)
    XCTAssertFalse(trigger.checkingDeparture)
    XCTAssertEqual(trigger.center, Pixel(772, 160))
    XCTAssertEqual(expirations, 0)
    feed(hidden, 250..<410)
    XCTAssertEqual(expirations, 1)
    XCTAssertFalse(trigger.checkingDeparture)
    XCTAssertNil(trigger.center)
    XCTAssertNil(trigger.impactTime)
  }

  func testBehindGapRequiresALockAndExposedMatWithoutAReturnOrReplacement() throws {
    let ball = try frame(ball: mark)
    let mat = try frame()
    let dark = try frame(mat: 8)
    for trigger in [try PortraitTrigger(zone: zone), try PortraitTrigger(ballRaw: mark)] {
      func feed(_ image: CVPixelBuffer, _ ticks: Range<Int>) {
        for tick in ticks {
          XCTAssertNotEqual(trigger.observe(image, at: Double(tick) / 240), .departed)
          XCTAssertFalse(trigger.coverExpired)
          XCTAssertNil(trigger.impactTime)
        }
      }
      feed(mat, 0..<80)
      feed(mat, 100..<180)
      XCTAssertNil(trigger.gapBall)
      feed(ball, 180..<260)
      XCTAssertNotNil(trigger.center)
      feed(ball, 280..<360)
      XCTAssertNotNil(trigger.center)
      feed(dark, 380..<460)
      XCTAssertNil(trigger.gapBall)
      feed(ball, 460..<540)
      feed(mat, 640..<720)  // Too long to associate with this lock.
      XCTAssertNil(trigger.gapBall)
      for replacement in [ball, try frame(ball: Pixel(685, 142))] {
        trigger.reset()
        feed(ball, 0..<80)
        feed(mat, 100..<110)
        XCTAssertNil(trigger.center)
        XCTAssertNotNil(trigger.gapBall)
        feed(replacement, 110..<200)
        XCTAssertNil(trigger.gapBall)
        XCTAssertNotNil(trigger.center)
      }
      trigger.reset()
      feed(ball, 0..<80)
      feed(mat, 100..<110)
      trigger.reset()
      feed(mat, 110..<200)
      XCTAssertNil(trigger.gapBall)

      trigger.reset()
      feed(ball, 0..<80)
      XCTAssertEqual(trigger.preview(mat, at: 100.0 / 240), .searching)
      XCTAssertNil(trigger.gapBall)
      trigger.reset()
      feed(ball, 0..<80)
      var expirations = 0
      for tick in 100..<200 {
        XCTAssertEqual(trigger.observe(mat, at: Double(tick) / 240), .searching)
        if trigger.coverExpired { expirations += 1 }
        XCTAssertNil(trigger.impactTime)
      }
      XCTAssertEqual(expirations, 1)
    }
  }

  func testBehindSavesInterruptedCoverForReviewAndKeepsTheNextDeparture() async throws {
    let setup = FullSwingClip(
      id: UUID(), requestedAt: Date(), club: "7 iron", mount: .portrait,
      capture: CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 200,
        camera: "Synthetic test", demo: false),
      viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil,
      focalPixels: 1360, upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
    let ball = try frame(ball: mark)
    let hidden = try frame(mat: 8)
    let mat = try frame()
    for skipped in [-1, 8, 9] {
      let saved = expectation(description: "One review and one normal clip")
      saved.expectedFulfillmentCount = 2
      saved.assertForOverFulfill = true
      let kept = expectation(description: "Keep uses the club selected at the tap")
      var events = [String]()
      let monitor = try PortraitMonitor(setup: setup, session: UUID(), sequence: 0, zone: zone) {
        event in
        switch event {
        case .checking: events.append("checking")
        case .review: events.append("review")
        case .departure: events.append("departure")
        case .saved(let clip):
          defer { try? FileManager.default.removeItem(at: clip.folder) }
          XCTAssertEqual(clip.club, "7 iron")
          XCTAssertEqual(clip.automatic?.reviewOnly == true, clip.automatic?.sequence == 1)
          XCTAssertNotNil(clip.automatic?.offsetSeconds)
          XCTAssertNotNil(clip.clock)
          XCTAssertFalse(clip.manuallyKept)
          saved.fulfill()
        case .kept(.success(let clip)):
          defer { try? FileManager.default.removeItem(at: clip.folder) }
          XCTAssertTrue(clip.manuallyKept)
          XCTAssertEqual(clip.club, "Driver")
          XCTAssertEqual(clip.teeMM, 35)
          kept.fulfill()
        case .kept(.failure(let error)):
          XCTFail(error.localizedDescription)
          kept.fulfill()
        case .failed(_, let error), .stopped(let error): XCTFail(error)
        default: break
        }
      }
      defer { monitor.stop() }
      // Sparse 240 Hz sensor ticks keep the movie small. The 83 ms gap is
      // large enough to reset the regulation lock but below the foam limit.
      // Skip the first frame without a ball (8) to straddle a possible hit,
      // or the next (9) to interrupt a cover. With no gap, let cover expire.
      // The next departure is within 600 ms of each review candidate.
      for n in 0..<34 where n != skipped {
        let image = n < 8 || (15..<22).contains(n) ? ball : (n < 15 && skipped != 8 ? hidden : mat)
        var description: CMVideoFormatDescription?
        XCTAssertEqual(CMVideoFormatDescriptionCreateForImageBuffer(
          allocator: nil, imageBuffer: image, formatDescriptionOut: &description), noErr)
        var timing = CMSampleTimingInfo(
          duration: CMTime(value: 1, timescale: 240),
          presentationTimeStamp: CMTime(value: Int64(24000 + n * 10), timescale: 240),
          decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        XCTAssertEqual(CMSampleBufferCreateReadyWithImageBuffer(
          allocator: nil, imageBuffer: image, formatDescription: try XCTUnwrap(description),
          sampleTiming: &timing, sampleBufferOut: &sample), noErr)
        monitor.observe(try XCTUnwrap(sample), pixel: image, up: V3(-1, 0, 0), info: setup.capture)
        if n == (skipped == 8 ? 9 : 8) {
          XCTAssertFalse(monitor.setClub(PortraitClubSelection("PW")))
        }
        try await Task.sleep(for: .milliseconds(5))
      }
      // No camera frame intervenes between the two club selections and Stop.
      XCTAssertTrue(monitor.setClub(PortraitClubSelection("Driver")))
      monitor.keepRecent()
      XCTAssertTrue(monitor.setClub(PortraitClubSelection("PW")))
      monitor.stop()
      XCTAssertFalse(monitor.setClub(PortraitClubSelection("9 iron")))
      XCTAssertEqual(events, ["checking", "review", "checking", "departure"])
      await fulfillment(of: [saved, kept], timeout: 10)
    }
  }

  func testBlankFrameLineAndCoveredViewDoNotTrigger() throws {
    let trigger = try PortraitTrigger(ballRaw: mark)
    XCTAssertTrue(observe(trigger, try frame(mat: 240), 0..<80).allSatisfy { $0 == .searching })
    XCTAssertTrue(observe(trigger, try frame(line: true), 80..<160).allSatisfy { $0 == .searching })
    XCTAssertEqual(observe(trigger, try frame(ball: mark), 160..<240).last, .armed)
    let covered = observe(trigger, try frame(mat: 8), 240..<330)
    XCTAssertFalse(covered.contains(.departed))
    XCTAssertEqual(covered.last, .searching)
  }

  func testResetsOnCameraGapAndUnsupportedMarks() throws {
    for invalid in [Pixel(-1, 20), Pixel(959, 539), Pixel(.nan, 1), Pixel(30, .infinity)] {
      XCTAssertThrowsError(try PortraitTrigger(ballRaw: invalid))
    }
    let trigger = try PortraitTrigger(ballRaw: mark)
    let ball = try frame(ball: mark)
    XCTAssertEqual(observe(trigger, ball, 0..<60).last, .armed)
    XCTAssertTrue(observe(trigger, try frame(), 120..<220).allSatisfy { $0 == .searching })
    XCTAssertNil(trigger.center)
    XCTAssertEqual(observe(trigger, ball, 220..<300).last, .armed)
    trigger.reset()
    XCTAssertEqual(trigger.observe(ball, at: 0), .searching)
    XCTAssertNil(trigger.center)
    XCTAssertEqual(trigger.observe(ball, at: .nan), .searching)
  }
}
