import AVFoundation
import CoreGraphics
import XCTest
import simd

@testable import SwingScope

final class LeadUltraWideTests: XCTestCase {
  private let formatFOV = 106.20069885253906
  private var lens: LeadOptics {
    LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240,
      fx: 360, fy: 361, cx: 484.5, cy: 266.5, focalSource: .frame,
      formatFOV: formatFOV, distortionCorrection: false)
  }

  private var up: V3 {
    let angle = 39.0 * Double.pi / 180
    return V3(0, cos(angle), -sin(angle))
  }

  func testPhysicalFormatAndFrameIntrinsicsStayInSensorCoordinates() throws {
    XCTAssertTrue(MainCameraOptics.supportsLead(width: 1920, height: 1080, minimum: 1, maximum: 240))
    XCTAssertFalse(MainCameraOptics.supportsLead(width: 1920, height: 1080, minimum: 1, maximum: 120))
    XCTAssertFalse(MainCameraOptics.supportsLead(width: 1280, height: 720, minimum: 1, maximum: 240))
    XCTAssertFalse(MainCameraOptics.supportsLead(width: 1920, height: 1080, minimum: 300, maximum: 480))
    XCTAssertEqual(StrikeCamera.exposureLimit(foam: false).seconds, 1.0 / 6000, accuracy: 1e-8)
    let base = MainCameraOptics.format(nominal: formatFOV, corrected: nil)
    func measurement(_ x: Float) -> LeadOptics {
      var m = matrix_identity_float3x3
      m[0].x = 720
      m[1].y = 722
      m[2].x = x
      m[2].y = 533.5
      let data = withUnsafeBytes(of: m) { Data($0) }
      return base.reading(matrix: data, width: 1920).lead(format: base, ultraWide: true,
        width: 1920, height: 1080, fps: 240, corrected: false)
    }
    let measured = measurement(969.5)
    XCTAssertTrue(measured.validForUltraWide)
    XCTAssertEqual(measured.focalSource, .frame)
    XCTAssertEqual(measured.cx, lens.cx)
    XCTAssertEqual(measured.cy, lens.cy)
    XCTAssertEqual(measured.fx, lens.fx)
    XCTAssertEqual(measured.fy, lens.fy)
    let fallback = measurement(.nan)
    XCTAssertTrue(fallback.validForUltraWide)
    XCTAssertEqual(fallback.focalSource, .format)
    XCTAssertEqual(fallback.fieldOfView, formatFOV, accuracy: 1e-8)
    XCTAssertFalse(measured.sameMount(as: fallback))
  }

  @MainActor func testNewLeadUsesMainAnglesAndPreservesHistoricalWideAlignment() {
    let monitor = StrikeMonitor(regulation: true)
    XCTAssertFalse(monitor.ultraWide)
    XCTAssertEqual(monitor.zoneCenter, CGPoint(x: 355, y: 329))
    XCTAssertEqual(MainCameraOptics.leadTiltDegrees, 47)
    XCTAssertEqual(monitor.leadAngleRange, "45°–75°")
    XCTAssertEqual(monitor.leadBallRange, 13.0...26.0)
    XCTAssertNil(StrikeProcessor.alignment(tilt: 39, roll: 0, ultraWide: true))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: 39, roll: 0))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: 32, roll: 0, ultraWide: true))
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: 45, roll: 2, ultraWide: true))
  }

  @MainActor func testMainBallLockOpensGuidedAimAndMovementDiscardsIt() throws {
    let pitch = 47 * Double.pi / 180
    var cadence = StereoCadence()
    for n in 0...144 { cadence.append(10 + Double(n) / 240) }
    let setup = try XCTUnwrap(StereoTrial.ballCalibration(
      heights: Array(repeating: 1.18, count: 6), centers: Array(repeating: Pixel(355, 329), count: 6),
      times: (1...6).map { 10 + Double($0) / 10 }, up: V3(0, cos(pitch), -sin(pitch)),
      focal: 1354, cadence: cadence, position: .lead, focalSource: .frame))
    let monitor = StrikeMonitor(regulation: true)
    monitor.openedCamera(rate: 240, ultraWide: false)
    monitor.installStereo(setup)
    monitor.observePose(tilt: 47, roll: 0)
    XCTAssertTrue(monitor.drawingAim)
    XCTAssertFalse(monitor.canStart)
    let a = CGPoint(x: 160, y: 340), b = CGPoint(x: 790, y: 330)
    monitor.drawAim(from: a, to: b)
    XCTAssertEqual(monitor.target, b)
    XCTAssertEqual(monitor.firstMark, a)
    XCTAssertEqual(monitor.direction, 1)
    XCTAssertFalse(monitor.marking)
    monitor.observePose(tilt: 50, roll: 0)
    XCTAssertNil(monitor.target)
    XCTAssertNil(monitor.firstMark)
    XCTAssertTrue(monitor.needsStereo)
    XCTAssertFalse(monitor.canStart)

    monitor.installStereo(setup)
    monitor.observePose(tilt: 47, roll: 0)
    monitor.drawAim(from: a, to: CGPoint(x: 225, y: 345))
    XCTAssertNotNil(monitor.markError)
    XCTAssertNil(monitor.target)
    monitor.undoAim()
    monitor.drawAim(from: b, to: b)
    XCTAssertEqual(monitor.firstMark, b)
    XCTAssertNil(monitor.target)
    monitor.drawAim(from: a, to: a)
    XCTAssertEqual(monitor.target, a)
    XCTAssertEqual(monitor.direction, -1)
  }

  @MainActor func testMainHeightRequiresUsableBallSize() {
    let pitch = 47 * Double.pi / 180
    func check(_ height: Double?) -> LeadBallIssue? {
      StrikeMonitor.ballSizeIssue(BallProbeReading(height: height, center: Pixel(355, 329),
        time: 1, up: V3(0, cos(pitch), -sin(pitch)), focal: 1354, cadence: StereoCadence()))
    }
    XCTAssertNil(check(1.2))
    XCTAssertEqual(check(0.65), .large)
    XCTAssertEqual(check(2.25), .small)
    XCTAssertNotNil(check(nil))
    XCTAssertNotNil(check(.nan))
    XCTAssertNil(LeadBallIssue.size(13))
    XCTAssertNil(LeadBallIssue.size(26))
  }

  @MainActor func testStoppedUltraWideKeepsSessionControlsUntilResume() throws {
    let monitor = StrikeMonitor(regulation: true)
    monitor.openedCamera(rate: 240, ultraWide: true)
    monitor.installStereo(try XCTUnwrap(trial(lens)))
    XCTAssertTrue(monitor.suspendForConfirmation())
    XCTAssertFalse(monitor.watching)
    XCTAssertTrue(monitor.needsStereo)
    func dashboard(paused: Bool = false, menu: Bool = false, reviewing: Bool = false) -> Bool {
      StrikeView.showsLabDashboard(watching: monitor.watching, paused: paused, menu: menu, reviewing: reviewing)
    }
    XCTAssertTrue(dashboard(menu: true))
    XCTAssertTrue(dashboard(paused: true))
    XCTAssertTrue(dashboard(paused: true, menu: true))
    XCTAssertFalse(dashboard(paused: true, reviewing: true))
    XCTAssertFalse(dashboard(), "Resuming after camera stop must show fresh setup")
    XCTAssertTrue(StrikeView.showsLabDashboard(watching: true, paused: false, menu: false, reviewing: false))
  }

  @MainActor func testManualHeightsBelongToTheLensThatActuallyOpened() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let main = try XCTUnwrap(SideLensHeight("3", position: .lead))
    let wide = try XCTUnwrap(SideLensHeight("3.1", position: .lead))
    main.save(.lead, defaults: defaults)
    let monitor = StrikeMonitor(regulation: true, defaults: defaults)
    monitor.openedCamera(rate: 240, ultraWide: true)
    XCTAssertNil(monitor.lensHeight)
    monitor.setLensHeight(wide)
    monitor.stop()
    XCTAssertTrue(monitor.needsStereo)
    monitor.openedCamera(rate: 240, ultraWide: false)
    XCTAssertEqual(monitor.lensHeight, main)
    monitor.openedCamera(rate: 240, ultraWide: true)
    XCTAssertEqual(monitor.lensHeight, wide)
    XCTAssertEqual(SideLensHeight.load(.lead, defaults: defaults), main)
  }

  @MainActor func testMeasuredWideBallRecentersTheTriggerZone() throws {
    let monitor = StrikeMonitor(regulation: true)
    monitor.openedCamera(rate: 240, ultraWide: true)
    monitor.installStereo(try XCTUnwrap(trial(lens)))
    XCTAssertEqual(monitor.zoneCenter.x, 320, accuracy: 0.01)
    XCTAssertEqual(monitor.zoneCenter.y, 285, accuracy: 0.01)
  }

  private func trial(_ k: LeadOptics?, position: StereoCalibration.Position = .lead) -> StereoTrial? {
    var cadence = StereoCadence()
    var window = SideBallWindow()
    var result: StereoTrial?
    let point = Pixel(320, 285)
    for i in 0...240 {
      let time = Double(i) / 240
      cadence.append(time)
      if i % 24 == 0 {
        result = window.observe(.init(height: 0.91, center: point, time: time, up: up,
          focal: 2 * (k?.fx ?? 360), cadence: cadence, focalSource: k?.focalSource ?? .frame, leadOptics: k),
          at: point, position: position, now: time + 0.01)
      }
    }
    return result
  }

  func testMissingMatrixUsesTheActiveFormatThroughoutAutomaticAndManual3DSetup() throws {
    for corrected in [nil, 101.5] as [Double?] {
      let base = MainCameraOptics.format(nominal: formatFOV, corrected: corrected)
      let k = base.reading(matrix: nil, width: 1920).lead(format: base, ultraWide: true,
        width: 1920, height: 1080, fps: 240, corrected: corrected != nil)
      XCTAssertTrue(k.validForUltraWide)
      XCTAssertEqual(k.focalSource, corrected == nil ? .format : .correctedFormat)
      let calibrated = try XCTUnwrap(trial(k))
      XCTAssertFalse(calibrated.measuredIntrinsics)
      XCTAssertEqual(calibrated.ballSetup?.focalSource, k.focalSource)
      let mount = StereoCalibration(trial: calibrated, position: .lead, manualHeightMeters: nil)
      let rest = StrikeSample(x: 320, y: 285, diameter: 11, time: 1)
      var c = Calibration.initial
      c.height = 0.91
      c.focal = k.fx
      c.up = up
      c.readout = 0.003
      c.tee = 0.01
      c.ball = Pixel(rest.x, rest.y)
      c.matStart = Pixel(210, 300)
      c.target = Pixel(690, 300)
      let burst = StrikeCapture(frames: [], samples: [rest], width: 960, height: 540,
        fov: k.fieldOfView, tilt: 39, roll: 0, direction: 1,
        placement: .init(lensCM: 91, teeMM: 10, first: c.matStart, second: c.target), leadOptics: k)
      let frozen = try XCTUnwrap(StrikeGround.frozenStereo(mount, burst: burst))
      let address = try XCTUnwrap(frozen.address)
      for manual in [false, true] {
        let measured = manual ? nil : frozen
        try LiveBall3D.checkAim(c, mount: measured, leadOptics: k)
        let space = try LiveBall3D.Setup(position: .lead, measured: measured, manual: manual,
          camera: c, hasAim: true, leadOptics: k).resolve()
        XCTAssertEqual(space.fx, 480 / tan((corrected ?? formatFOV) * .pi / 360), accuracy: 1e-8)
        XCTAssertEqual(space.cx, 479.5)
        XCTAssertEqual(space.cy, 269.5)
        XCTAssertLessThan(simd_distance(space.rest, address.centerMeters), 1e-6)
        XCTAssertNotNil(space.forward)
      }
    }
  }

  func testStableBallSetupRoundTripsAndCannotBeReusedOnAnotherLens() throws {
    XCTAssertNil(trial(nil))
    XCTAssertNil(trial(lens, position: .trail))
    let value = try XCTUnwrap(trial(lens))
    var decoded = try JSONDecoder().decode(StereoTrial.self, from: JSONEncoder().encode(value))
    XCTAssertTrue(decoded.handoffPassed)
    XCTAssertEqual(decoded.version, 14)
    XCTAssertEqual(decoded.highSpeed?.cx, 969.5)
    XCTAssertEqual(decoded.highSpeed?.cy, 533.5)
    XCTAssertEqual(decoded.highSpeed?.fy, 722)
    let calibration = StereoCalibration(trial: decoded, position: .lead, manualHeightMeters: nil)
    let rest = StrikeSample(x: 320, y: 285, diameter: 11, time: 1)
    var burst = StrikeCapture(frames: [], samples: [rest], width: 960, height: 540,
      fov: lens.fieldOfView, tilt: 39, roll: 0, direction: 1,
      placement: .init(lensCM: 91, teeMM: 10, first: Pixel(210, 300), second: Pixel(690, 300)),
      leadOptics: lens)
    let frozen = try XCTUnwrap(StrikeGround.frozenStereo(calibration, burst: burst))
    XCTAssertEqual(try XCTUnwrap(frozen.heightMeters), 0.91, accuracy: 1e-9)
    let address = try XCTUnwrap(frozen.address)
    XCTAssertEqual(simd_dot(address.groundMeters, up), -0.91, accuracy: 1e-8)
    XCTAssertEqual(address.centerMeters.x / address.centerMeters.z,
      lens.ray(Pixel(rest.x, rest.y)).x, accuracy: 1e-8)
    XCTAssertNotNil(address.forward)
    let aim = StrikeProcessor.Aim(x: rest.x, y: rest.y, direction: 1, placement: burst.placement,
      stereoID: decoded.id)
    let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: burst.fov, tilt: burst.tilt, roll: 0,
      close: false, stereo: calibration, leadOptics: lens))
    let origin = address.groundMeters
    for lane in [ground.guide, ground.following(rest)] {
      let start = try XCTUnwrap(lane.axis.first)
      XCTAssertEqual(start.x, lens.cx + lens.fx * origin.x / origin.z, accuracy: 1e-6)
      XCTAssertEqual(start.y, lens.cy - lens.fy * origin.y / origin.z, accuracy: 1e-6)
    }
    burst.leadOptics = nil
    XCTAssertNil(StrikeGround.frozenStereo(calibration, burst: burst)?.heightMeters)
    decoded.version = 13
    XCTAssertFalse(decoded.handoffPassed)
  }

  func testOffAxisSmallBallSilhouetteMeasuresHeightOnTheWideLens() throws {
    let k = lens
    let tap = Pixel(320, 290)
    let center = k.ray(tap) * 1.56
    let axis = simd_normalize(center)
    let horizontal = simd_normalize(simd_cross(axis, up))
    let vertical = simd_cross(axis, horizontal)
    let angle = asin(radius / simd_length(center))
    let ctx = try XCTUnwrap(CGContext(data: nil, width: 1920, height: 1080, bitsPerComponent: 8,
      bytesPerRow: 1920 * 4, space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    ctx.setFillColor(gray: 0.18, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: 1920, height: 1080))
    for i in 0..<180 {
      let a = Double(i) * .pi / 90
      let ray = axis + tan(angle) * (horizontal * cos(a) + vertical * sin(a))
      let point = CGPoint(x: 2 * k.cx + 1 + 2 * k.fx * ray.x / ray.z,
        y: 1079 - 2 * k.cy + 2 * k.fy * ray.y / ray.z)
      if i == 0 { ctx.move(to: point) } else { ctx.addLine(to: point) }
    }
    ctx.closePath()
    ctx.setFillColor(gray: 0.8, alpha: 1)
    ctx.fillPath()
    let frame = try XCTUnwrap(ctx.makeImage())
    let fit = try XCTUnwrap(BallSilhouette.landscapeFit(frame, at: Pixel(321, 290),
      up: up, focal: k.fx, leadOptics: k))
    XCTAssertLessThan(fit.center.distance(tap), 0.4)
    XCTAssertEqual(fit.drop, radius - simd_dot(center, up), accuracy: 0.03)
    XCTAssertNil(BallSilhouette.landscapeFit(frame, at: tap, up: up, focal: k.fx))
  }

  func testNoReadRetainsRawLumaApproachFramesAndOpticalProvenance() throws {
    let round = RoundRecord(.shotLab, camera: .lead)
    var legacyCalls = 0
    let processor = StrikeProcessor(leadTrigger: .init(update: { _ in
      legacyCalls += 1
      return true
    }, reset: {}))
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, club: "7 iron", sessionID: round.id,
      placement: .init(lensCM: 91, teeMM: 10, first: Pixel(210, 300), second: Pixel(690, 300)),
      nativeFlight: true, archiveVideo: true)
    let mat = [UInt8](repeating: 55, count: 960 * 540)
    var ball = mat
    for y in 265...275 {
      for x in 315...325 where hypot(Double(x - 320), Double(y - 270)) < 4.5 {
        ball[960 * y + x] = 222
      }
    }
    var captured: StrikeCapture?
    for n in 0...76 {
      let frame = n < 46 ? ball : mat
      let result = frame.withUnsafeBufferPointer { pixels in
        processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
          time: Double(n) / 240, fov: lens.fieldOfView, tilt: 39, roll: 0, aim: aim,
          revision: 1, exposure: 0.0004, leadOptics: lens, iso: 640, exposureOffset: -0.8)
      }
      if let burst = result?.burst { captured = burst }
    }
    let burst = try XCTUnwrap(captured)
    XCTAssertTrue(burst.isUltraWideLead)
    XCTAssertEqual(legacyCalls, 0)
    XCTAssertEqual(burst.samples.count, 1)
    XCTAssertGreaterThanOrEqual(burst.departure, 17)
    XCTAssertGreaterThanOrEqual(burst.frames.count - burst.departure, 25)
    let window = burst.frames[(burst.departure - 12)...(burst.departure + 24)]
    XCTAssertEqual(window.count, 37)
    XCTAssertEqual(try XCTUnwrap(window.first?.time), 34.0 / 240, accuracy: 1e-8)
    XCTAssertEqual(try XCTUnwrap(window.last?.time), 70.0 / 240, accuracy: 1e-8)
    XCTAssertEqual(burst.frames.first?.pixels, Data(ball))
    XCTAssertEqual(burst.frames.last?.pixels, Data(mat))
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    try burst.save(in: root)
    let dir = root.appendingPathComponent(burst.id.uuidString)
    let saved = try SavedImpact.load(dir, name: "Strike")
    XCTAssertEqual(saved.metadata.leadOptics, lens)
    XCTAssertEqual(saved.reading, "No read")
    let data = try Data(contentsOf: dir.appendingPathComponent("capture.json"))
    let metadata = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    XCTAssertEqual(metadata["readoutSource"] as? String, "estimated")
    XCTAssertEqual(metadata["requestedClipID"] as? String, burst.id.uuidString)
    XCTAssertEqual((metadata["frameOptics"] as? [Any])?.count, burst.frames.count)
    XCTAssertEqual((metadata["deviceISO"] as? [Double])?.first, 640)
    XCTAssertEqual((metadata["exposureOffsetEV"] as? [Double])?.last, -0.8)
    let shot = try StrikeAttempt(burst).sessionShot(in: round)
    XCTAssertEqual(shot.capture.leadOptics, lens)
    XCTAssertEqual(shot.capture.iso, 640)
    XCTAssertEqual(shot.capture.camera, lens.label)
    XCTAssertNil(shot.launchForPlay)
  }

  func testColoredAddressUsesChromaButKeepsOriginalSensorPixels() throws {
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, nativeFlight: true)
    let processor = StrikeProcessor()
    let luma = [UInt8](repeating: 90, count: 960 * 540)
    var chroma = [UInt8](repeating: 128, count: 1920 * 540)
    for y in 265...275 {
      for x in 315...325 where hypot(Double(x - 320), Double(y - 270)) < 4.5 {
        chroma[1920 * y + 2 * x + 1] = 210
      }
    }
    var captured: StrikeCapture?
    luma.withUnsafeBufferPointer { pixels in
      for n in 0...76 {
        if n == 46 { chroma = [UInt8](repeating: 128, count: 1920 * 540) }
        let result = chroma.withUnsafeBufferPointer { color in
          processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(n) / 240, fov: lens.fieldOfView, tilt: 39, roll: 0, aim: aim,
            revision: 1, chroma: .init(bytes: color.baseAddress!, width: 960, height: 540,
              pitch: 1920), leadOptics: lens)
        }
        if let burst = result?.burst { captured = burst }
      }
    }
    let burst = try XCTUnwrap(captured)
    XCTAssertFalse(burst.requestedLeadVideo)
    XCTAssertEqual(burst.samples.first?.x ?? 0, 320, accuracy: 0.5)
    XCTAssertEqual(burst.frames.first?.pixels, Data(luma))
    XCTAssertEqual(burst.frames.last?.pixels, Data(luma))
  }

  func testDimSmallBallDisappearsButPracticePassesAndObstructionsStayUnscored() throws {
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, zoneRadius: 84, nativeFlight: true)
    let mat = [UInt8](repeating: 17, count: 960 * 540)
    let chroma = [UInt8](repeating: 128, count: 1920 * 540)
    var ball = mat
    var cover = mat
    for y in 259...281 {
      for x in 309...331 {
        if hypot(Double(x - 320), Double(y - 270)) < 3.65 { ball[960 * y + x] = 39 }
        cover[960 * y + x] = 6
      }
    }
    func replay(_ frame: (Int) -> [UInt8]) -> [StrikeCapture] {
      let processor = StrikeProcessor()
      var captures = [StrikeCapture]()
      var observed = false
      chroma.withUnsafeBufferPointer { color in
        for i in 0...85 {
          let update = frame(i).withUnsafeBufferPointer { pixels in
            processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
              time: Double(i) / 240, fov: lens.fieldOfView, tilt: 45, roll: 0, aim: aim,
              revision: 1, chroma: .init(bytes: color.baseAddress!, width: 960, height: 540,
                pitch: 1920), leadOptics: lens)
          }
          if i < 45, update?.ball != nil { observed = true }
          if let burst = update?.burst { captures.append(burst) }
        }
      }
      XCTAssertTrue(observed)
      return captures
    }
    XCTAssertTrue(replay { (45...51).contains($0) ? cover : ball }.isEmpty)
    XCTAssertTrue(replay { $0 < 45 ? ball : cover }.isEmpty)
    let result = replay { $0 < 45 ? ball : mat }
    XCTAssertEqual(result.count, 1)
    let burst = try XCTUnwrap(result.first)
    XCTAssertEqual(try XCTUnwrap(burst.samples.first?.diameter), 7.3, accuracy: 0.75)
    XCTAssertEqual(burst.frames.first?.pixels, Data(ball))
    XCTAssertNil(burst.launch)
  }
}
