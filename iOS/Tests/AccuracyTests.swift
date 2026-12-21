import CoreVideo
import XCTest

@testable import SwingScope

final class AccuracyTests: XCTestCase {
  func testSignedRowTiming() throws {
    for timing in [-0.0035, 0, 0.004, 0.006] {
      var sweep = SensorSweep()
      for i in 0..<240 {
        let direction = i % 120 < 60 ? 1.0 : -1.0
        let x = 680.0 + 9 * Double(min(i % 120, 120 - i % 120))
        sweep.edges.append(.init(time: Double(i) / 240, x: x,
          skew: 11 + direction * 2160 * timing + 0.05 * sin(Double(i)), polarity: 1))
        if i == 59 { XCTAssertNil(sweep.estimate(limit: 1 / 240)) }
      }
      let t = sweep.estimate(limit: 1 / 240)
      if timing > 0.005 { XCTAssertNil(t) }
      else { XCTAssertEqual(try XCTUnwrap(t), timing, accuracy: 0.00005) }
    }
  }
}

extension AccuracyTests {
  func testScreenHemAndHeading() throws {
    let left = Pixel(120, 350), right = Pixel(840, 354)
    let endpoints = try XCTUnwrap(ScreenHem.fit(left: left, right: right) { x, y in
      if x % 8 == 0 { return 20 }
      return y < 352 ? 220 : 25
    })
    XCTAssertEqual(endpoints.0.y, 352, accuracy: 1.1)
    XCTAssertEqual(endpoints.1.y, 352, accuracy: 1.1)
    XCTAssertNil(ScreenHem.fit(left: left, right: right) { _, _ in 40 })
    var c = Calibration.initial
    c.up = V3(0, 1, 0)
    c.focal = 700
    c.ball = Pixel(450, 460)
    c.matStart = endpoints.0
    c.target = endpoints.1
    c.screenEdge = true
    let pose = try c.solve()
    XCTAssertEqual(pose.forward.z, 1, accuracy: 1e-6)
    XCTAssertEqual(pose.right.x, 1, accuracy: 1e-6)
    c.matStart = right
    c.target = left
    XCTAssertThrowsError(try c.solve())
  }
}

extension AccuracyTests {
  func testCenterTrackThroughContrastReversal() throws {
    var c = Calibration.initial
    c.up = V3(0, 1, 0)
    c.focal = 700
    c.ball = Pixel(470, 480)
    c.matStart = Pixel(150, 380)
    c.target = Pixel(810, 380)
    c.screenEdge = true
    let pose = try c.solve()
    var track = ContrastTrack()
    for i in 0..<18 {
      let t = (Double(i) - 1.4) / 240
      track.times.append(1 + Double(i) / 240)
      let p = c.project(pose.center + V3(1, 13, 43) * t)
      let h = ContrastHit(pixel: p, diameter: 9, major: 11, contrast: i < 7 ? 80 : -80,
        green: 200, threshold: 23)
      track.frames.append(t > 0 ? [h, h] : [])
    }
    let path = track.linked(rest: c.ball, readout: 0)
    XCTAssertGreaterThan(path.count, 10)
    XCTAssertEqual(Set(path.map { $0.time }).count, path.count)
    let launch = try XCTUnwrap(track.estimate(c))
    XCTAssertEqual(launch.mph, 100.5, accuracy: 3)
    XCTAssertEqual(launch.direction, 1.33, accuracy: 1)
    track.times[2] = track.times[1]
    XCTAssertNil(track.estimate(c))
  }
}

extension AccuracyTests {
  func testMarkedModeRequiresOpticalAgreement() {
    let launch = Launch(mph: 100, elevation: 15, direction: 0, impactSeconds: 0, medianPixelError: 0)
    func result(_ votes: [SpinVote?]) -> SpinReading {
      AutomaticSpin.resolve(launch: launch, foam: nil, windows: votes,
        models: SpinModels.current, opticalOnly: true)
    }
    let v = SpinVote(rpm: 3000, axis: -5, score: 0.91)
    XCTAssertEqual(result([]).source, .unavailable)
    XCTAssertNil(result([nil, v, v]).rpm)
    XCTAssertEqual(result([v, v]).source, .optical)
    XCTAssertEqual(result([v, v]).axisDegrees, -5)
  }
}

extension AccuracyTests {
  func testRotationInterpolationPreservesAcceptance() throws {
    XCTAssertEqual(RotationFit.offset(-1.5625, -0.0625, -0.5625), 0.25, accuracy: 1e-9)
    XCTAssertEqual(RotationFit.offset(0, 0, 0), 0)
    XCTAssertEqual(RotationFit.offset(1, 0, 1), 0)
    let a = SpinVote(rpm: 3100, axis: 6, score: 0.9, fineRPM: 3140, fineAxis: 5.4)
    let b = SpinVote(rpm: 3400, axis: 6, score: 0.95, fineRPM: 3360, fineAxis: 5.7)
    XCTAssertNil(AutomaticSpin.optical([a, b]))
    let match = try XCTUnwrap(AutomaticSpin.optical([a, a]))
    XCTAssertEqual(match.rpm, 3140)
    XCTAssertEqual(match.axisDegrees, 5.4)
  }
}

extension AccuracyTests {
  func testCenteredOrientationIsConditionalOnDelivery() throws {
    let delivery = ClubImpact.Delivery(speed: 85, path: -3, attack: -4, speedError: 3, count: 7)
    let face = try XCTUnwrap(ClubImpact.orientation(head: 0.26, delivery: delivery,
      elevation: 19, direction: -3, foam: false))
    XCTAssertEqual(face.face, -3, accuracy: 0.001)
    XCTAssertEqual(face.faceToPath, 0, accuracy: 0.001)
    XCTAssertGreaterThan(face.loft, 19)
    let right = try XCTUnwrap(ClubImpact.orientation(head: 0.26, delivery: delivery,
      elevation: 19, direction: 2, foam: false))
    XCTAssertGreaterThan(right.face, 2)
    XCTAssertGreaterThan(right.faceToPath, 5)
    XCTAssertNil(ClubImpact.orientation(head: 0.26, delivery: .init(
      speed: 85, path: -3, attack: -4, speedError: 12, count: 7),
      elevation: 19, direction: 2, foam: false))
  }
}

extension AccuracyTests {
  func testScreenHemStaysInsideFractionalBoundary() {
    for (a, b) in [(12.0, 525.0), (525.0, 12.0)] {
      _ = ScreenHem.fit(left: Pixel(100.49, a), right: Pixel(200.49, b)) { x, y in
        XCTAssertTrue((0..<960).contains(x) && (0..<540).contains(y))
        return 0
      }
    }
  }

  func testSensorSweepFromPixels() throws {
    var sample: CVPixelBuffer?
    XCTAssertEqual(CVPixelBufferCreate(nil, 1920, 1080, kCVPixelFormatType_32BGRA,
      nil, &sample), kCVReturnSuccess)
    let image = try XCTUnwrap(sample)
    var sweep = SensorSweep()
    // Eight pixels per frame at 240 Hz. A 2.5 ms scan adds 4.8 px of skew.
    for i in 0..<256 {
      let direction = (i % 128 < 64) ? 1.0 : -1.0
      let intercept = 700 + 8 * min(i % 128, 128 - i % 128)
      XCTAssertEqual(CVPixelBufferLockBaseAddress(image, []), kCVReturnSuccess)
      let raw = try XCTUnwrap(CVPixelBufferGetBaseAddress(image))
      for j in 2...8 {
        let row = raw.advanced(by: 108 * j * CVPixelBufferGetBytesPerRow(image))
        let boundary = Double(intercept) + (11 + direction * 4.8) * Double(j - 5) / 10
        let col = Int(boundary)
        memset(row, 15, col * 4)
        memset(row.advanced(by: col * 4), Int32(230 - 215 * (boundary - Double(col))), 4)
        memset(row.advanced(by: (col + 1) * 4), 230, (1919 - col) * 4)
      }
      CVPixelBufferUnlockBaseAddress(image, [])
      sweep.sample(image, at: Double(i) / 240)
    }
    XCTAssertEqual(try XCTUnwrap(sweep.estimate(limit: 1 / 240)), 0.0025, accuracy: 0.00004)
  }
}

extension AccuracyTests {
  @MainActor func testMarkedModeRestoresOnRealignment() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    defaults.set("Regulation", forKey: "SwingScope.practiceBall")
    let session = Session()
    session.demo = false
    session.phase = .setup
    session.setOpticalOnly(true, defaults: defaults)
    XCTAssertEqual(Session.liveSetup(defaults: defaults).opticalOnly, true)
    session.setOpticalOnly(false, defaults: defaults)
    XCTAssertEqual(Session.liveSetup(defaults: defaults).opticalOnly, false)
  }
}

extension AccuracyTests {
  func testConfirmShortDepartureAcrossBrightBackground() throws {
    var c = Calibration.initial
    c.up = V3(0, 1, 0)
    c.focal = 540
    c.height = 0.8
    c.ball = Pixel(485, 495)
    c.target = Pixel(670, 380)
    let pose = try c.solve()
    let velocity = pose.forward * 58 + pose.up * 14
    var contrast = ContrastTrack()
    var early = [Detection]()
    for frame in -4...12 {
      let t = (Double(frame) + 0.5) / 240
      let time = 0.28 + t
      contrast.times.append(time)
      if t < 0 {
        contrast.frames.append([])
        continue
      }
      let position = pose.center + velocity * (t / (1 + 0.15 * t)) - pose.up * (4.903325 * t * t)
      let pixel = c.project(position)
      let diameter = c.focal * 2 * c.ballRadius / position.z
      let hit = ContrastHit(pixel: pixel, diameter: diameter, major: diameter + 2,
        contrast: frame < 6 ? 80 : -80, green: 180, threshold: 23)
      contrast.frames.append([hit])
      if frame < 4 {
        early.append(.init(pixel: pixel, diameter: diameter, time: time, probability: 0.95))
      }
    }

    let slow = Launch(mph: 20, elevation: 15, direction: 1, impactSeconds: 0.28, medianPixelError: 1)
    var late = early
    for i in late.indices { late[i].time += 0.04 }
    XCTAssertTrue(ContrastTrack.needsConfirmation(departureEnd: early.last?.time, selected: late, launch: slow))
    XCTAssertFalse(ContrastTrack.needsConfirmation(departureEnd: early.last?.time, selected: early, launch: slow))
    XCTAssertFalse(ContrastTrack.needsConfirmation(departureEnd: nil, selected: late, launch: nil))
    XCTAssertNil(Estimator.fit(early, c))
    let recovered = try XCTUnwrap(
      contrast.confirmedLaunch(departure: early, calibration: c, duration: 0.5))
    XCTAssertGreaterThanOrEqual(recovered.path.count, 8)
    let rescue = Analysis(times: [], track: recovered.path, launch: recovered.launch,
      status: "Confirmed", departureConfirmedAt: early.last?.time)
    var fallback = Analysis(times: [], track: early, launch: slow, status: "BallNet")
    XCTAssertTrue(rescue.needsFallback)
    XCTAssertEqual(rescue.choosingFallback(fallback).status, "BallNet")
    // The second object starts after the detector lost the ball but
    // before the independent contrast track ends.
    XCTAssertLessThan(try XCTUnwrap(late.first).time, try XCTUnwrap(recovered.path.last).time)
    fallback.track = late
    let chosen = rescue.choosingFallback(fallback)
    XCTAssertEqual(chosen.replacedTrailLaunch?.mph, slow.mph)
    XCTAssertFalse(chosen.needsFallback)
    fallback.launch = nil
    XCTAssertEqual(rescue.choosingFallback(fallback).launch?.mph, recovered.launch.mph)
    XCTAssertTrue(rescue.choosingFallback(fallback).needsFallback)
    XCTAssertFalse(ContrastTrack.needsConfirmation(
      departureEnd: early.last?.time, selected: late, launch: recovered.launch))
    XCTAssertEqual(recovered.launch.mph, 133.47, accuracy: 2)
    XCTAssertEqual(recovered.launch.direction, 0, accuracy: 1)
    XCTAssertNil(contrast.confirmedLaunch(
      departure: Array(early.dropLast()), calibration: c, duration: 0.5))
    XCTAssertNil(contrast.confirmedLaunch(departure: early, calibration: c, duration: 0.6))
    var conflict = early
    conflict[1].pixel.x += 6
    XCTAssertNil(contrast.confirmedLaunch(departure: conflict, calibration: c, duration: 0.5))
    var gap = early
    gap[2].time = gap[1].time
    XCTAssertFalse(ContrastTrack.fastDeparture(gap, duration: 0.5))
    var dark = contrast
    dark.frames = dark.frames.map { _ in [] }
    XCTAssertNil(dark.confirmedLaunch(departure: early, calibration: c, duration: 0.5))
    c.foam = PracticeBall()
    XCTAssertNil(contrast.confirmedLaunch(departure: early, calibration: c, duration: 0.5))
  }
}
