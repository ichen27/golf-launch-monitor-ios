import XCTest
import simd

@testable import SwingScope

final class StrikeTrackerTests: XCTestCase {
  // Leave bright padding after every row to catch accidental width-based indexing.
  private struct Image {
    static let width = 960, height = 540, pitch = 976
    var data: [UInt8]

    init() {
      data = [UInt8](repeating: 255, count: Self.pitch * Self.height)
      for y in 0..<Self.height {
        for x in 0..<Self.width {
          data[y * Self.pitch + x] = UInt8(65 + (7 * x + 13 * y) % 17)
        }
      }
    }

    mutating func ball(x: Double, y: Double, diameter: Double = 17) {
      let r = diameter / 2
      for v in max(0, Int(y - r - 1))...min(Self.height - 1, Int(y + r + 1)) {
        for u in max(0, Int(x - r - 1))...min(Self.width - 1, Int(x + r + 1)) {
          let alpha = min(1, max(0, r + 0.5 - hypot(Double(u) - x, Double(v) - y)))
          let k = v * Self.pitch + u
          data[k] = UInt8((Double(data[k]) * (1 - alpha) + 224 * alpha).rounded())
        }
      }
    }

    mutating func cover(
      x: Int, y: Int, halfWidth: Int = 22, halfHeight: Int = 17, luma: UInt8 = 31
    ) {
      for row in (y - halfHeight)...(y + halfHeight) {
        for col in (x - halfWidth)...(x + halfWidth) {
          data[row * Image.pitch + col] = luma
        }
      }
    }

    func observe(_ tracker: StrikeTracker, _ frame: Int, fps: Double = 240) -> [StrikeSample]? {
      data.withUnsafeBufferPointer { bytes in
        tracker.process(
          luma: bytes.baseAddress!, width: Self.width, height: Self.height, stride: Self.pitch,
          time: Double(frame) / fps)
      }
    }
  }

  func testLeadAutomaticSetupNeedsOneBallInsideTheSearchArea() {
    var image = Image()
    let ball = StrikeSample(x: 355, y: 329, diameter: 19, time: 0)
    func crowded(_ image: Image) -> Bool {
      image.data.withUnsafeBufferPointer { bytes in
        StrikeTracker.hasSecondBall(in: bytes.baseAddress!, width: Image.width, height: Image.height,
          stride: Image.pitch, x: 355, y: 329, radius: 84, beside: ball)
      }
    }
    image.ball(x: 355, y: 329, diameter: 19)
    image.ball(x: 651, y: 329, diameter: 19)
    XCTAssertFalse(crowded(image))
    image.ball(x: 408, y: 315, diameter: 19)
    XCTAssertTrue(crowded(image))
  }

  func testPlayBoxCoversAllFourCornersBeforeAndAfterCalibration() throws {
    let p = LeadMount.fieldAddress
    for (tilt, roll) in [(38.0, -6.0), (38, 6), (47, 6), (50, 0), (75, -1.5)] {
      let a = tilt * .pi / 180, r = roll * .pi / 180
      let up = V3(sin(r) * cos(a), cos(r) * cos(a), -sin(a))
      let line = try XCTUnwrap(LeadMount.cameraLine(through: Pixel(190, 210), up: up))
      for calibrated in [true, false] {
        let aim = StrikeProcessor.Aim(x: p.x, y: p.y, direction: 1, zoneRadius: LeadMount.fieldRadius,
          placement: .init(lensCM: 110, teeMM: 0, first: calibrated ? line.0 : nil,
            second: calibrated ? line.1 : nil, cameraRelative: calibrated), searchBox: true)
        let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: 70.65, tilt: tilt, roll: roll, close: false))
        for x in [182.0, 421] {
          for y in [205.0, 409] {
            XCTAssertTrue(ground.contains(StrikeSample(x: x, y: y, diameter: 18, time: 0)))
          }
        }
        XCTAssertFalse(ground.contains(StrikeSample(x: 424, y: 306, diameter: 18, time: 0)))
      }
    }
  }

  func testSunlitBallAgainstGrassWithShadowAcrossTheBox() throws {
    var image = Image()
    // Bright grass joins the ball at both original proposal thresholds.
    // The rim still has sufficient local contrast for a measured lock.
    image.cover(x: 288, y: 307, halfWidth: 38, halfHeight: 38, luma: 143)
    image.ball(x: 288, y: 307, diameter: 19)
    func lock(searchBox: Bool) -> StrikeSample? {
      let tracker = StrikeTracker(seedX: 288, seedY: 307, direction: 1,
        zoneRadius: LeadMount.fieldRadius, searchBox: searchBox)
      for frame in 0..<20 { XCTAssertNil(image.observe(tracker, frame)) }
      return tracker.locked
    }
    XCTAssertNil(lock(searchBox: false))
    XCTAssertEqual(try XCTUnwrap(lock(searchBox: true)).diameter, 19, accuracy: 1)
  }

  func testSpareBallOutsideBoxDoesNotHideOrCrowdNextBall() throws {
    let p = LeadMount.fieldAddress, r = LeadMount.fieldRadius
    let aim = StrikeProcessor.Aim(x: p.x, y: p.y, direction: 1, zoneRadius: r,
      placement: .init(lensCM: 120, teeMM: 0, first: nil, second: nil), searchBox: true)
    let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: 70.65, tilt: 42, roll: 3, close: false))
    let tracker = StrikeTracker(seedX: p.x, seedY: p.y, direction: 1, zoneRadius: r, searchBox: true)
    func observe(_ image: Image, start: Int) throws -> StrikeSample {
      try image.data.withUnsafeBufferPointer { bytes in
        for n in start..<(start + 22) {
          XCTAssertNil(tracker.process(luma: bytes.baseAddress!, width: 960, height: 540, stride: Image.pitch,
            time: Double(n) / 240, inZone: ground.contains))
        }
        return try XCTUnwrap(tracker.locked)
      }
    }
    func crowded(_ image: Image, _ ball: StrikeSample) -> Bool {
      image.data.withUnsafeBufferPointer { bytes in
        StrikeTracker.hasSecondBall(in: bytes.baseAddress!, width: 960, height: 540, stride: Image.pitch,
          x: p.x, y: p.y, radius: r, beside: ball, searchBox: true)
      }
    }
    var first = Image()
    first.ball(x: 185, y: 210)
    first.ball(x: 433, y: 307) // Nearer to the search center, outside the visible box.
    let left = try observe(first, start: 0)
    XCTAssertEqual(left.x, 185, accuracy: 1)
    XCTAssertFalse(crowded(first, left))
    var glint = first
    glint.ball(x: 216, y: 218, diameter: 10)
    glint.ball(x: 225, y: 405, diameter: 10)
    XCTAssertFalse(crowded(glint, left))
    var nearby = first
    nearby.ball(x: 216, y: 218, diameter: 15)
    XCTAssertTrue(crowded(nearby, left))
    first.ball(x: 418, y: 404)
    XCTAssertTrue(crowded(first, left))
    // Camera frames stop during review. A fresh address must search the whole box.
    var next = Image()
    next.ball(x: 418, y: 404)
    let right = try observe(next, start: 480)
    XCTAssertEqual(right.x, 418, accuracy: 1)
    XCTAssertFalse(crowded(next, right))
    next.ball(x: 225, y: 212, diameter: 10)
    XCTAssertTrue(crowded(next, right))
  }

  func testImpactGroundFollowsLensAndReprojectsTwoMatMarks() throws {
    let fov = 360 * atan(480.0 / 750) / Double.pi
    var aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, zoneRadius: 84,
      placement: .init(lensCM: 160, teeMM: 0, first: nil, second: nil))
    let lead = try XCTUnwrap(StrikeGround(aim: aim, fov: fov, tilt: 58, roll: 0, close: false))
    XCTAssertEqual(lead.calibration.focal, 750, accuracy: 0.001)
    XCTAssertEqual(lead.calibration.up.z, -sin(58 * .pi / 180), accuracy: 0.001)
    XCTAssertGreaterThan(lead.guide.axis[1].x, lead.guide.axis[0].x)
    XCTAssertLessThan(lead.guide.left[3].y, lead.guide.left[0].y)
    XCTAssertLessThan(lead.guide.corners[2].x, lead.guide.corners[1].x)
    let address = StrikeSample(x: 385, y: 270, diameter: 17.26, time: 0)
    let shifted = lead.following(address)
    XCTAssertEqual(shifted.corners, lead.guide.corners)
    XCTAssertEqual(shifted.ball, Pixel(385, 270))
    XCTAssertGreaterThan(shifted.axis[0].x, lead.guide.axis[0].x + 60)
    let rolled = try XCTUnwrap(StrikeGround(aim: aim, fov: 65, tilt: 55, roll: 5, close: false))
    XCTAssertGreaterThan(rolled.guide.axis[1].y, rolled.guide.axis[0].y)
    XCTAssertNotEqual(rolled.guide.corners, lead.guide.corners)
    XCTAssertNil(StrikeGround(aim: aim, fov: 65, tilt: .nan, roll: 0, close: false))
    XCTAssertNil(StrikeGround(aim: aim, fov: 0, tilt: 55, roll: 0, close: false))

    // The line is marked on the far edge of the mat. Its projection at the
    // nearer ball has a different screen slope from the tapped line.
    aim = .init(x: 320, y: 270, direction: -1, zoneRadius: 84, placement: .init(
      lensCM: 160, teeMM: 0, first: Pixel(680, 185), second: Pixel(310, 85)))
    let left = try XCTUnwrap(StrikeGround(aim: aim, fov: fov, tilt: 58, roll: 0, close: false))
    let a = left.guide.axis[0], b = left.guide.axis[1]
    XCTAssertLessThan(b.x, a.x)
    XCTAssertLessThan(b.y, a.y)
    let slope = (b.y - a.y) / (b.x - a.x)
    XCTAssertGreaterThan(abs(slope - 100.0 / 370), 0.01)
    XCTAssertEqual(simd_dot(left.forward, left.calibration.up), 0, accuracy: 1e-10)
  }

  func testCloseMatAndBallDiameterAgreeAtKnownTeePlacement() throws {
    let aim = StrikeProcessor.Aim(x: 400, y: 335, direction: 1, zoneRadius: 84,
      placement: .init(lensCM: 120, teeMM: 35, first: nil, second: nil))
    let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: 360 * atan(480.0 / 750) / .pi,
      tilt: 52.38, roll: 0, close: true))
    // Independent pinhole observation from testCloseDriverReturnsTargetAzimuthFromRightMovingPixels.
    let ball = StrikeSample(x: 396.033, y: 330.722, diameter: 23.670, time: 0)
    XCTAssertTrue(ground.contains(ball))
    XCTAssertEqual(try XCTUnwrap(ground.lensEstimateCM(ball)), 120, accuracy: 0.1)
    XCTAssertGreaterThan(ground.guide.axis[1].x, ground.guide.axis[0].x)
    XCTAssertLessThan(ground.guide.axis[1].y, ground.guide.axis[0].y)
  }

  func testProjectedImpactMaskAndLiveClubUseTheSameSensorFrame() throws {
    let processor = StrikeProcessor()
    let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, zoneRadius: 84,
      placement: .init(lensCM: 160, teeMM: 0, first: nil, second: nil))
    let ground = try XCTUnwrap(StrikeGround(aim: aim, fov: 65, tilt: 58, roll: 0, close: false))
    func packed(_ image: Image) -> [UInt8] {
      (0..<540).flatMap { image.data[$0 * Image.pitch..<($0 * Image.pitch + 960)] }
    }
    var mat = Image()
    mat.ball(x: 402, y: 190)
    XCTAssertFalse(ground.guide.contains(Pixel(402, 190)))
    var state: StrikeProcessor.Update?
    func feed(_ range: ClosedRange<Int>, _ image: Image) {
      packed(image).withUnsafeBufferPointer { bytes in
        for i in range {
          if let update = processor.observe(luma: bytes.baseAddress!, width: 960, height: 540,
            stride: 960, time: Double(i) / 240, fov: 65, tilt: 58, roll: 0, aim: aim,
            revision: 0, inZone: ground.contains) { state = update }
        }
      }
    }
    feed(0...30, mat)
    XCTAssertNil(state?.detected, "The corner was inside the old pixel square.")
    var rest = mat
    rest.ball(x: 385, y: 270)
    feed(31...70, rest)
    XCTAssertEqual(try XCTUnwrap(state?.ball).x, 385, accuracy: 0.5)
    XCTAssertNil(state?.clubEdge)
    var approach = rest
    for y in 254...286 {
      for x in 337...360 { approach.data[y * Image.pitch + x] = 180 }
    }
    feed(71...92, approach)
    let head = try XCTUnwrap(state?.clubEdge)
    XCTAssertEqual(head.x, 360.5, accuracy: 0.5)
    XCTAssertEqual(head.y, 270, accuracy: 0.5)
    XCTAssertEqual(head.time, state?.ball?.time)
    feed(93...116, rest)
    XCTAssertNil(state?.clubEdge, "A previous approach must not stay on the next preview.")
    XCTAssertNil(state?.burst)
  }

  func testLaunchFromProjectedPixelsThroughStrikeProcessor() throws {
    // A 55 m/s shot, 19° up, 4° right. Projected at f=750 px, 60° down,
    // depth 1.875 m, 0.4 m behind center. Impact is 0.45 frames after rest.
    // Project the center at each row's exposure time (3 ms top-to-bottom).
    // Round disks preserve the off-axis projected area of a 42.67 mm ball.
    let points = [
      (319.50, 269.50, 17.26), (364.02, 264.14, 17.53), (449.97, 253.81, 18.14),
      (543.01, 242.66, 18.93), (644.03, 230.61, 19.96), (754.04, 217.52, 21.29),
      (874.25, 203.26, 22.97),
    ]
    let shot = try capture(
      points, processor: StrikeProcessor(), tilt: 60, aim: .init(x: 321, y: 271, direction: 1))
    XCTAssertFalse(shot.close)
    XCTAssertFalse(shot.closeDriver)
    XCTAssertEqual(shot.samples.count, 7)
    XCTAssertEqual(shot.frames[shot.departure].time, 23.0 / 240)
    let launch = try XCTUnwrap(shot.launch)
    XCTAssertEqual(launch.speedMPS, 55, accuracy: 1)
    XCTAssertEqual(launch.elevationDeg, 19, accuracy: 1)
    XCTAssertEqual(launch.azimuthDeg, 4, accuracy: 1)
  }

  private func capture(
    _ points: [(Double, Double, Double)], processor: StrikeProcessor, tilt: Double,
    aim: StrikeProcessor.Aim
  ) throws -> StrikeCapture {
    let mat = Image()
    var shots = [StrikeCapture]()
    for frame in 0...44 {
      var image = mat
      let index = max(0, frame - 22)
      if index < points.count {
        let (x, y, diameter) = points[index]
        image.ball(x: x, y: y, diameter: diameter)
      }
      let update = image.data.withUnsafeBufferPointer { bytes in
        processor.observe(
          luma: bytes.baseAddress!, width: Image.width, height: Image.height, stride: Image.pitch,
          time: Double(frame) / 240, fov: 360 * atan(480.0 / 750) / .pi, tilt: tilt, roll: 0,
          aim: aim, revision: 0)
      }
      if let shot = update?.burst { shots.append(shot) }
    }
    XCTAssertEqual(shots.count, 1)
    return try XCTUnwrap(shots.first)
  }

  func testCloseDriverReturnsTargetAzimuthFromRightMovingPixels() throws {
    // Driver on a 35 mm tee, camera 0.10 m behind, 0.75 m right and 1.20 m high.
    // Independent pinhole projection at f=750 px, yaw 19.12°, tilt 52.38°,
    // 3 ms readout, impact 0.46 frames after rest. The ball leaves after four frames.
    let points = [
      (396.033, 330.722, 23.670), (483.984, 291.394, 23.225), (620.693, 230.300, 22.905),
      (751.772, 171.766, 22.966), (877.508, 115.661, 23.269),
    ]
    let shot = try capture(
      points, processor: StrikeProcessor(close: true, closeDriver: true), tilt: 52.38,
      aim: .init(x: 400, y: 335, direction: 1))
    XCTAssertTrue(shot.close)
    XCTAssertTrue(shot.closeDriver)
    XCTAssertTrue(shot.closeGeometryIsValid)
    XCTAssertEqual(shot.samples.count, points.count)
    let launch = try XCTUnwrap(shot.launch)
    XCTAssertEqual(launch.speedMPS, 74, accuracy: 1)
    XCTAssertEqual(launch.elevationDeg, 9, accuracy: 1)
    XCTAssertEqual(launch.azimuthDeg, -4, accuracy: 1)
    // A clear launch alone cannot establish how the head met the ball.
    let result = StrikeAttempt(shot, opticalEnabled: true)
    XCTAssertNil(result.optical)
    XCTAssertNil(result.club)
    XCTAssertNil(result.spin.rpm)
    XCTAssertNil(result.flight)
    var local = shot
    local.close = false
    XCTAssertEqual(try XCTUnwrap(local.launch).azimuthDeg, -23.12, accuracy: 1)
  }

  func testCloseRequiresSupportedPlacementAndRate() {
    let rest = StrikeSample(x: 400, y: 335, diameter: 22, time: 0)
    func valid(
      direction: Double = 1, tilt: Double = 52.38, roll: Double = 0,
      fps: Double = 240, ball: StrikeSample? = nil
    ) -> Bool {
      let frames = (0..<10).map { StrikeCapture.Frame(time: Double($0) / fps, pixels: Data()) }
      return StrikeCapture(
        frames: frames, samples: [ball ?? rest], width: 960, height: 540, fov: 68,
        tilt: tilt, roll: roll, direction: direction, close: true
      ).closeGeometryIsValid
    }
    XCTAssertTrue(valid())
    XCTAssertFalse(valid(direction: -1))
    XCTAssertFalse(valid(tilt: 58))
    XCTAssertFalse(valid(roll: 2))
    XCTAssertFalse(valid(fps: 120))
    XCTAssertFalse(valid(ball: .init(x: 310, y: 335, diameter: 22, time: 0)))
    XCTAssertFalse(valid(ball: .init(x: 400, y: 335, diameter: 16, time: 0)))
    XCTAssertFalse(valid(ball: .init(x: 400, y: 335, diameter: 36, time: 0)))
  }

  func testFindsSubpixelBallAndTracksBothDirectionsAt240FPS() throws {
    let mat = Image()
    for sign in [-1.0, 1.0] {
      let x = 480.3 - 180 * sign
      let y = 288.7
      let tracker = StrikeTracker(seedX: x + 15, seedY: y - 12, direction: sign)
      var still = mat
      still.ball(x: x, y: y)
      for i in 0...16 { XCTAssertNil(still.observe(tracker, i)) }
      let lock = try XCTUnwrap(tracker.locked)
      XCTAssertEqual(lock.x, x, accuracy: 0.25)
      XCTAssertEqual(lock.y, y, accuracy: 0.25)
      XCTAssertEqual(lock.diameter, 17, accuracy: 0.35)
      for i in 1...7 {
        var moving = mat
        let step = Double(i)
        moving.ball(x: x + sign * (75 * step - 30), y: y - 12 * step, diameter: 17 + 0.6 * step)
        XCTAssertNil(moving.observe(tracker, 16 + i))
      }
      let result = try XCTUnwrap((24...40).compactMap { mat.observe(tracker, $0) }.first)
      XCTAssertEqual(result.count, 8)
      XCTAssertEqual(result.first?.time, 16.0 / 240.0)
      for (i, ball) in result.enumerated() where i > 0 {
        XCTAssertEqual(ball.time, Double(16 + i) / 240)
        XCTAssertEqual(ball.x, x + sign * (75 * Double(i) - 30), accuracy: 0.35)
        XCTAssertEqual(ball.y, y - 12 * Double(i), accuracy: 0.35)
        XCTAssertEqual(ball.diameter, 17 + 0.6 * Double(i), accuracy: 0.35)
      }
      XCTAssertNil(tracker.locked)
    }
  }

  func testStreakAndUnchangedWhiteSpotDoNotBecomeFlightAt120FPS() throws {
    let tracker = StrikeTracker(seedX: 380, seedY: 280, direction: 1)
    var mat = Image()
    mat.ball(x: 851, y: 269, diameter: 64)
    var still = mat
    still.ball(x: 380, y: 280, diameter: 64)
    for i in 0...12 { XCTAssertNil(still.observe(tracker, i, fps: 120)) }
    XCTAssertNotNil(tracker.locked)
    var streak = mat
    for x in stride(from: 450, through: 720, by: 3) {
      streak.ball(x: Double(x), y: 270, diameter: 64)
    }
    XCTAssertNil(streak.observe(tracker, 13, fps: 120))
    let shots = (14...26).compactMap { mat.observe(tracker, $0, fps: 120) }
    XCTAssertEqual(shots.count, 1)
    XCTAssertEqual(shots.first?.count, 1)
    XCTAssertEqual(shots.first?.first?.time, 12.0 / 120)
  }

  func testTemporaryOcclusionAndMissingFramesDoNotTrigger() {
    let mat = Image()
    var still = mat
    still.ball(x: 330, y: 300)
    let tracker = StrikeTracker(seedX: 330, seedY: 300, direction: 1)
    for i in 0...20 { XCTAssertNil(still.observe(tracker, i)) }
    XCTAssertNotNil(tracker.locked)
    for i in 21...25 { XCTAssertNil(mat.observe(tracker, i)) }
    for i in 26...60 { XCTAssertNil(still.observe(tracker, i)) }
    XCTAssertEqual(tracker.locked?.time, 60.0 / 240)
    for i in 80...110 { XCTAssertNil(mat.observe(tracker, i)) }
    XCTAssertNil(tracker.locked)
  }

  func testLeadConfirmsTheRimWhenBrightTurfMergesWithTheBall() throws {
    var still = Image()
    still.ball(x: 330, y: 300, diameter: 22)
    var merged = still
    // On alternating frames a bright stripe breaks the horizontal proposal,
    // but leaves enough of the circular edge to measure it directly.
    merged.cover(x: 366, y: 300, halfWidth: 25, halfHeight: 5, luma: 214)
    let lead = StrikeTracker(seedX: 330, seedY: 300, direction: 1)
    let gone = StrikeTracker(seedX: 330, seedY: 300, direction: 1)
    let excluded = StrikeTracker(seedX: 330, seedY: 300, direction: 1)
    let mat = Image()
    for i in 0...18 {
      let normal = i.isMultiple(of: 2)
      let image = normal ? still : merged
      XCTAssertNil(image.observe(lead, i))
      XCTAssertNil((normal ? still : mat).observe(gone, i))
      XCTAssertNil(image.data.withUnsafeBufferPointer { bytes in
        excluded.process(luma: bytes.baseAddress!, width: Image.width, height: Image.height,
          stride: Image.pitch, time: Double(i) / 240, inZone: { _ in normal })
      })
    }
    let ball = try XCTUnwrap(lead.locked)
    XCTAssertEqual(ball.x, 330, accuracy: 0.5)
    XCTAssertEqual(ball.diameter, 22, accuracy: 0.5)
    XCTAssertNil(gone.locked)
    XCTAssertNil(excluded.locked)
  }

  func testLeadRecoversOnlyAValidatedFlightWhenTheAddressBackgroundChanges() throws {
    // The club hides turf near the ball while the tracker locks. On departure
    // the turf reappears, so a simple difference from address never clears.
    let flight = [
      (364.02, 264.14, 17.53), (449.97, 253.81, 18.14), (543.01, 242.66, 18.93),
      (644.03, 230.61, 19.96), (754.04, 217.52, 21.29), (874.25, 203.26, 22.97),
    ]
    let mat = Image()
    var address = mat
    address.cover(x: 320, y: 270, halfWidth: 23, halfHeight: 23)
    address.ball(x: 319.5, y: 269.5, diameter: 17.26)
    func replay(_ points: [(Double, Double, Double)], obstruction: Image? = nil,
      returns: Bool = false, tilt: Double = 60, reviewOnly: Bool = false, ultraWide: Bool = false,
      file: StaticString = #filePath, line: UInt = #line) -> [StrikeCapture] {
      let processor = StrikeProcessor()
      let aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, nativeFlight: ultraWide)
      let format = MainCameraOptics.format(nominal: 106.2, corrected: nil)
      let optics = ultraWide ? format.lead(format: format, ultraWide: true, width: 1920,
        height: 1080, fps: 240, corrected: false) : nil
      var captures = [StrikeCapture]()
      var reviews = [Double]()
      for i in 0...56 {
        var image = i <= 22 || (returns && i >= 43) ? address : (obstruction ?? mat)
        if points.indices.contains(i - 23) {
          let point = points[i - 23]
          image.ball(x: point.0, y: point.1, diameter: point.2)
        }
        let update = image.data.withUnsafeBufferPointer { bytes in
          processor.observe(luma: bytes.baseAddress!, width: Image.width, height: Image.height,
            stride: Image.pitch, time: Double(i) / 240, fov: optics?.fieldOfView ?? (360 * atan(480.0 / 750) / .pi),
            tilt: tilt, roll: 0, aim: aim, revision: 0, leadOptics: optics)
        }
        if let burst = update?.burst { captures.append(burst) }
        if let time = update?.reviewTime { reviews.append(time) }
      }
      // The normal burst and review-only history must never double-save.
      XCTAssertEqual(reviews, reviewOnly ? [22.0 / 240] : [], file: file, line: line)
      return captures
    }
    let shots = replay(flight)
    XCTAssertEqual(shots.count, 1)
    let shot = try XCTUnwrap(shots.first)
    XCTAssertEqual(try XCTUnwrap(shot.launch).speedMPS, 55, accuracy: 2)
    XCTAssertEqual(shot.samples.first?.time, 22.0 / 240)
    XCTAssertTrue(replay(flight, returns: true).isEmpty)
    var club = mat
    club.cover(x: 320, y: 270, halfWidth: 22, halfHeight: 22, luma: 70)
    XCTAssertTrue(replay(flight, obstruction: club).isEmpty)
    // A contrasting logo at the old ball center must not make the otherwise
    // uniform club look like exposed turf, even with a plausible flight.
    club.cover(x: 317, y: 270, halfWidth: 3, halfHeight: 6, luma: 82)
    club.cover(x: 323, y: 270, halfWidth: 2, halfHeight: 6, luma: 58)
    XCTAssertTrue(replay(flight, obstruction: club).isEmpty)
    XCTAssertTrue(replay([]).isEmpty)
    XCTAssertTrue(replay(Array(flight.prefix(1))).isEmpty)
    XCTAssertTrue(replay(Array(flight.prefix(2)), reviewOnly: true).isEmpty)
    XCTAssertTrue(replay(Array(flight.prefix(3)), reviewOnly: true).isEmpty)
    // Only 0.5× retains a raw temporal window on short outward motion.
    // None of the weak optical sightings may supply a launch directly.
    let short = try XCTUnwrap(replay(Array(flight.prefix(2)), tilt: 39, ultraWide: true).first)
    XCTAssertEqual(short.samples.count, 1)
    XCTAssertNil(short.launch)
    XCTAssertFalse(short.requestedLeadVideo)
    XCTAssertTrue(replay(Array(flight.prefix(2)), returns: true, ultraWide: true).isEmpty)
    XCTAssertTrue(replay([], ultraWide: true).isEmpty)
    XCTAssertTrue(replay(flight, tilt: 39).isEmpty)
    // A reflection with real motion but incompatible flight geometry.
    var glint = flight
    glint[3].0 += 21
    XCTAssertTrue(replay(glint, reviewOnly: true).isEmpty)
  }

  func testLeadPracticePassKeepsAddressThroughFullCoverAndGlint() throws {
    try practicePass(searchBox: false)
    try practicePass(searchBox: true)
  }

  private func practicePass(searchBox: Bool) throws {
    let mat = Image()
    var ball = mat
    ball.ball(x: 330, y: 300)
    var club = mat
    club.cover(x: 330, y: 300)
    let p = searchBox ? LeadMount.fieldAddress : Pixel(330, 300)
    let tracker = StrikeTracker(seedX: p.x, seedY: p.y, direction: 1,
      zoneRadius: searchBox ? LeadMount.fieldRadius : 32, searchBox: searchBox)
    for i in 0...20 { XCTAssertNil(ball.observe(tracker, i)) }
    // The original 75 ms timeout occurs before the club clears at 92 ms.
    for i in 21...42 {
      var frame = club
      if i == 23 || i == 24 { frame.ball(x: 379 + Double(i - 23) * 40, y: 300) }
      XCTAssertNil(frame.observe(tracker, i))
    }
    XCTAssertEqual(try XCTUnwrap(tracker.locked).time, 20.0 / 240)
    XCTAssertNil(ball.observe(tracker, 43))
    XCTAssertEqual(try XCTUnwrap(tracker.locked).time, 43.0 / 240)
    // A real shot can immediately follow the rehearsal.
    for i in 44...47 {
      var flight = mat
      flight.ball(x: 330 + Double(i - 43) * 55, y: 300 - Double(i - 43) * 10)
      XCTAssertNil(flight.observe(tracker, i))
    }
    let shots = (48...70).compactMap { mat.observe(tracker, $0) }
    XCTAssertEqual(shots.count, 1)
    XCTAssertEqual(shots.first?.count, 5)
    XCTAssertEqual(shots.first?.first?.time, 43.0 / 240)
  }

  func testLeadFindsLateFlightAfterFullCoverWithoutInventingRestFrames() throws {
    let mat = Image()
    for fps in [120.0, 240.0] {
      for sign in [-1.0, 1.0] {
        var ball = mat
        ball.ball(x: 480, y: 270)
        var club = mat
        club.cover(x: 480, y: 270)
        let tracker = StrikeTracker(seedX: 480, seedY: 270, direction: sign)
        for i in 0...20 { XCTAssertNil(ball.observe(tracker, i, fps: fps)) }
        let lastHidden = 20 + Int(fps * 0.025)
        for i in 21...lastHidden { XCTAssertNil(club.observe(tracker, i, fps: fps)) }
        for i in 1...4 {
          var flight = mat
          flight.ball(x: 480 + sign * Double(i) * 60, y: 270 - Double(i) * 8)
          XCTAssertNil(flight.observe(tracker, lastHidden + i, fps: fps))
        }
        let shots = ((lastHidden + 5)...50).compactMap { mat.observe(tracker, $0, fps: fps) }
        XCTAssertEqual(shots.count, 1)
        let samples = try XCTUnwrap(shots.first)
        XCTAssertEqual(samples.count, 5)
        XCTAssertEqual(samples.first?.time, 20 / fps)
        XCTAssertEqual(samples.dropFirst().first?.time, Double(lastHidden + 1) / fps)
        XCTAssertEqual(try XCTUnwrap(samples.last).x, 480 + sign * 240, accuracy: 0.35)
        // The 18 ms launch fit limit still applies to the saved raw observations.
        XCTAssertNil(StrikeLaunch.solve(samples: samples, width: 960, height: 540,
          horizontalFOVDegrees: 65, downTiltDegrees: 58, direction: sign))
      }
    }
  }

  func testLeadLowContrastHeadHidesTurfUntilReleaseOrBallReturn() throws {
    let mat = Image()
    var ball = mat
    ball.ball(x: 330, y: 300)
    var club = mat
    // Turf spans 65...81, so this head matches its mean without retaining
    // the texture. A high-contrast foreground test alone cannot see it.
    club.cover(x: 330, y: 300, luma: 73)
    for practice in [true, false] {
      let tracker = StrikeTracker(seedX: 330, seedY: 300, direction: 1)
      for i in 0...20 { XCTAssertNil(ball.observe(tracker, i)) }
      for i in 21...40 { XCTAssertNil(club.observe(tracker, i)) }
      XCTAssertEqual(try XCTUnwrap(tracker.locked).time, 20.0 / 240)
      var shots = [[StrikeSample]]()
      for i in 41...65 {
        var frame = practice ? ball : mat
        if !practice && i <= 45 {
          frame.ball(x: 330 + Double(i - 40) * 55, y: 300 - Double(i - 40) * 9)
        }
        if let shot = frame.observe(tracker, i) { shots.append(shot) }
      }
      if practice {
        XCTAssertTrue(shots.isEmpty)
        XCTAssertEqual(tracker.locked?.time, 65.0 / 240)
      } else {
        XCTAssertEqual(shots.count, 1)
        let samples = try XCTUnwrap(shots.first)
        XCTAssertGreaterThan(samples.count, 2)
        XCTAssertEqual(samples.first?.time, 20.0 / 240)
        XCTAssertEqual(samples.dropFirst().first?.time, 41.0 / 240)
      }
    }
  }

  func testLeadAbandonsLongCoverAndPasserbyWithoutCooldownOrStaleBuffer() throws {
    let mat = Image()
    var ball = mat
    ball.ball(x: 330, y: 300)
    for broad in [false, true] {
      var obstruction = mat
      let size = broad ? 90 : 20
      obstruction.cover(x: 330, y: 300, halfWidth: size, halfHeight: size)
      let processor = StrikeProcessor()
      let aim = StrikeProcessor.Aim(x: 330, y: 300, direction: 1, club: "Driver")
      var bursts = [StrikeCapture]()
      func feed(_ i: Int, _ image: Image) {
        let update = image.data.withUnsafeBufferPointer { bytes in
          processor.observe(luma: bytes.baseAddress!, width: Image.width, height: Image.height,
            stride: Image.pitch, time: Double(i) / 240, fov: 65, tilt: 58, roll: 0,
            aim: aim, revision: 0)
        }
        if let capture = update?.burst { bursts.append(capture) }
      }
      for i in 0...20 { feed(i, ball) }
      feed(21, obstruction)
      XCTAssertEqual(processor.collectingFlight, !broad)
      for i in 22...52 { feed(i, obstruction) }
      XCTAssertFalse(processor.collectingFlight)
      XCTAssertTrue(bursts.isEmpty)
      for i in 53...71 { feed(i, ball) }
      for i in 72...75 {
        var flight = mat
        flight.ball(x: 330 + Double(i - 71) * 60, y: 300 - Double(i - 71) * 6)
        feed(i, flight)
      }
      for i in 76...96 { feed(i, mat) }
      XCTAssertEqual(bursts.count, 1)
      let burst = try XCTUnwrap(bursts.first)
      XCTAssertEqual(burst.samples.count, 5)
      XCTAssertGreaterThan(try XCTUnwrap(burst.frames.first?.time), 52.0 / 240)
    }
  }

  func testShadedBallWithBrightClutterAndPartialClubCoverage() throws {
    // Bright paint can make a global threshold higher than a shaded ball.
    var mat = Image()
    for y in 192...221 {
      for x in 300...380 { mat.data[y * Image.pitch + x] = 245 }
    }
    var resting = mat
    for y in 260...280 {
      for x in 375...395 where hypot(Double(x - 385), Double(y - 270)) <= 10 {
        resting.data[y * Image.pitch + x] = 122
      }
    }
    var covered = resting
    for y in 245...295 {
      for x in 360...383 { covered.data[y * Image.pitch + x] = 180 }
    }
    for foam in [false, true] {
      let tracker = StrikeTracker(seedX: 320, seedY: 270, direction: 1, zoneRadius: 84, foam: foam)
      for i in 0...20 { XCTAssertNil(mat.observe(tracker, i)) }
      XCTAssertNil(tracker.locked)
      for i in 21...50 { XCTAssertNil(resting.observe(tracker, i)) }
      XCTAssertEqual(try XCTUnwrap(tracker.locked).x, 385, accuracy: 1)
      for i in 51...95 { XCTAssertNil(covered.observe(tracker, i)) }
      XCTAssertNotNil(tracker.locked)
      var moving = mat
      moving.ball(x: 457, y: 267, diameter: 20)
      XCTAssertNil(moving.observe(tracker, 96))
      let events = (97...120).compactMap { mat.observe(tracker, $0) }
      XCTAssertEqual(events.count, 1)
      let track = try XCTUnwrap(events.first)
      XCTAssertEqual(track.count, 2)
      XCTAssertEqual(try XCTUnwrap(track.last).x, 457, accuracy: 1)
    }
  }

  func testSavingDoesNotRearmOnSameDeparture() throws {
    let mat = Image()
    var ball = mat
    ball.ball(x: 320, y: 270)
    let processor = StrikeProcessor()
    let sessionID = UUID()
    var aim = StrikeProcessor.Aim(x: 320, y: 270, direction: 1, zoneRadius: 84,
      editing: true, club: "7 iron", sessionID: sessionID)
    var bursts = [StrikeCapture]()
    var state: StrikeProcessor.Update?
    func send(_ frames: ClosedRange<Int>, _ image: Image, revision: Int) {
      image.data.withUnsafeBufferPointer { data in
        for frame in frames {
          let update = processor.observe(luma: data.baseAddress!, width: Image.width,
            height: Image.height, stride: Image.pitch, time: Double(frame) / 240, fov: 65,
            tilt: 58, roll: 0, aim: aim, revision: revision)
          if let update { state = update }
          if let burst = update?.burst { bursts.append(burst) }
        }
      }
    }
    send(0...25, ball, revision: 0)
    XCTAssertNotNil(state?.detected)
    XCTAssertNil(state?.ball)
    send(26...50, mat, revision: 0)
    XCTAssertTrue(bursts.isEmpty)
    aim.editing = false
    send(51...80, ball, revision: 1)
    XCTAssertNotNil(state?.ball)
    send(81...105, mat, revision: 1)
    XCTAssertEqual(bursts.count, 1)
    XCTAssertEqual(bursts.first?.club, "7 iron")
    XCTAssertEqual(bursts.first?.sessionID, sessionID)
    aim.club = "PW"
    send(106...150, ball, revision: 2)
    send(151...180, mat, revision: 2)
    XCTAssertEqual(bursts.count, 1)
    send(181...300, ball, revision: 2)
    send(301...340, mat, revision: 2)
    XCTAssertEqual(bursts.count, 2)
    XCTAssertEqual(bursts.last?.club, "PW")
  }

  func testFoamRemainsLockedBehindClubUntilTheBallLeaves() throws {
    let mat = Image()
    var still = mat
    still.ball(x: 330, y: 300, diameter: 20)
    let tracker = StrikeTracker(seedX: 330, seedY: 300, direction: 1, zoneRadius: 84, foam: true)
    for i in 0...20 { XCTAssertNil(still.observe(tracker, i)) }
    XCTAssertNotNil(tracker.locked)
    // At address the club covers the lower cap long enough to look like a departure.
    var covered = still
    for row in 302...311 {
      for x in 300...360 { covered.data[row * Image.pitch + x] = 60 }
    }
    for i in 21...65 { XCTAssertNil(covered.observe(tracker, i)) }
    XCTAssertEqual(tracker.locked?.time, 65.0 / 240)
    let events = (66...89).compactMap { mat.observe(tracker, $0) }
    XCTAssertEqual(events.count, 1)
    XCTAssertEqual(events.first?.first?.time, 65.0 / 240)
    XCTAssertNil(tracker.locked)
  }

  func testAlignmentMarkDoesNotSplitTheBallOrMaskDeparture() throws {
    let mat = Image()
    let tracker = StrikeTracker(seedX: 310, seedY: 300, direction: 1)
    for i in 0...17 {
      let x = i > 16 ? 390 : 310
      var image = mat
      image.ball(x: Double(x), y: 300)
      for y in 295...305 { image.data[y * Image.pitch + x] = 72 }
      XCTAssertNil(image.observe(tracker, i))
    }
    let shot = try XCTUnwrap((18...40).compactMap { mat.observe(tracker, $0) }.first)
    XCTAssertEqual(shot.count, 2)
    XCTAssertEqual(try XCTUnwrap(shot.first).diameter, 17, accuracy: 0.35)
    XCTAssertEqual(try XCTUnwrap(shot.last).x, 390, accuracy: 0.35)
  }

  func testIgnoresClippedAndUnstableBalls() {
    let mat = Image()
    var edge = mat
    edge.ball(x: 5, y: 160)
    let clipped = StrikeTracker(seedX: 7, seedY: 160, direction: 1)
    let walking = StrikeTracker(seedX: 330, seedY: 160, direction: 1)
    for i in 0...30 {
      XCTAssertNil(edge.observe(clipped, i))
      var moving = mat
      moving.ball(x: 300 + Double(i) * 2, y: 160)
      XCTAssertNil(moving.observe(walking, i))
    }
    XCTAssertNil(clipped.locked)
    XCTAssertNil(walking.locked)
  }
}
