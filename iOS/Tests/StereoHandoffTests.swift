import XCTest

@testable import SwingScope

final class StereoHandoffTests: XCTestCase {
  /// A stationary texture rendered through different intrinsics. A known crop
  /// changes both focal length and principal point. Drift is *not* in that model.
  private func frame(
    focal: Double = 300, principal: Double = 191.5,
    drift: Double = 0, brightness: Double = 0, hiddenZoom: Double = 1,
    blank: Bool = false, tiled: Bool = false
  ) -> StereoFrame {
    var pixels = [UInt8]()
    for y in 0..<216 {
      for x in 0..<384 {
        let u = (Double(x) - principal - drift) * 300 / (focal * hiddenZoom)
        let v = (Double(y) - 107.5) * 300 / (focal * hiddenZoom)
        var value = 110 + 34 * sin(u * 0.63 + v * 0.13) + 29 * cos(u * 0.19 - v * 0.79)
        value += 25 * sin(0.051 * u * v / 10 + 0.023 * u * u)
        value += 15 * cos(0.003 * v * v - 0.007 * u * v)
        if tiled { value = ((x / 3 + y / 3) % 2 == 0) ? 80 : 180 }
        if blank { value = 100 }
        pixels.append(UInt8(clamping: Int(value + brightness)))
      }
    }
    return StereoFrame(
      width: 384, height: 216, luma: pixels, fx: focal, fy: focal,
      cx: principal, cy: 107.5, pts: 2)
  }

  func testExposureNeedsContinuousReadingsForEachLens() {
    var main = StereoExposureStability(), ultra = StereoExposureStability()
    for i in 0..<30 {
      let time = 1 + Double(i) / 30
      let iso = i.isMultiple(of: 2) ? 100.0 : 104.0
      XCTAssertEqual(main.observe(time: time, duration: 0.015, iso: iso), i >= 9)
      XCTAssertFalse(ultra.observe(time: time, duration: 0.015, iso: 100 + Double(i)))
    }
    XCTAssertFalse(main.observe(time: 2, duration: 0.016, iso: 100))
    main = StereoExposureStability()
    for i in 0..<10 {
      XCTAssertFalse(main.observe(time: 3 + Double(i) / 100, duration: 0.016, iso: 100))
    }
  }

  func testExposureRejectsCompensatingChangesAndRecoversAfterSettling() {
    var lens = StereoExposureStability()
    for i in 0..<20 {
      let iso = 100 + Double(i)
      XCTAssertFalse(lens.observe(time: 1 + Double(i) / 30, duration: 2 / iso, iso: iso))
    }
    for i in 0..<10 {
      XCTAssertEqual(lens.observe(time: 2 + Double(i) / 30, duration: 0.012, iso: 150), i >= 9)
    }
  }

  func testExposureRestartsAfterBadSamplesAndTimeDiscontinuities() {
    var stable = StereoExposureStability()
    for i in 0...30 { _ = stable.observe(time: 1 + Double(i) / 30, duration: 0.01, iso: 100) }
    let invalid: [(Double, Double, Double)] = [
      (2, 0.01, 100), (1.99, 0.01, 100), (2.1, 0.01, 100), (.nan, 0.01, 100),
      (2.03, .infinity, 100), (2.03, 0, 100), (2.03, 0.01, .nan), (2.03, 0.01, -1)
    ]
    for (time, duration, iso) in invalid {
      var lens = stable
      XCTAssertFalse(lens.observe(time: time, duration: duration, iso: iso))
      XCTAssertFalse(lens.observe(time: 2.06, duration: 0.01, iso: 100))
    }
  }

  func testStationarySetupCanPairEveryPhaseAtThirtyFPS() {
    // Sweep one complete frame interval, including the half-frame blind spot.
    var failed = [Int]()
    for tick in 0..<100 {
      let phase = Double(tick) / 3000
      var matcher = StereoPairMatcher<Int>()
      var accepted = 0, next = 0.0
      for frame in 0..<290 {
        for lens in 0...1 {
          let time = Double(frame) / 30 + (lens == 1 ? phase : 0)
          guard time >= next else { continue }
          if let pair = matcher.offer(frame, seconds: time, lens: lens) {
            let delta = Double(pair.main - pair.ultra) / 30 - phase
            XCTAssertLessThanOrEqual(abs(delta), 0.0170001)
            accepted += 1
            next = time + 0.4
          }
        }
        if accepted == 3 { break }
      }
      if accepted < 3 { failed.append(tick) }
    }
    XCTAssertTrue(failed.isEmpty, "Unpairable start phases in 1/3000 s ticks: \(failed)")
  }

  func testSetupPairsAcrossOneFrameOfCallbackLagOnEitherLens() {
    for early in 0...1 {
      var matcher = StereoPairMatcher<Int>()
      XCTAssertNil(matcher.offer(0, seconds: 0, lens: early))
      for i in 0..<5 {
        XCTAssertNil(matcher.offer(i + 1, seconds: Double(i + 1) / 30, lens: early))
        let pair = matcher.offer(i, seconds: Double(i) / 30 + 0.001, lens: 1 - early)
        XCTAssertEqual(pair?.main, i)
        XCTAssertEqual(pair?.ultra, i)
      }
      matcher.clearPending()
      XCTAssertNil(matcher.offer(5, seconds: 5.0 / 30 + 0.001, lens: 1 - early))
      XCTAssertEqual(matcher.stats.matchedTimes, 5)
    }
  }

  func testSetupChoosesNearestAndDiscardsOlderOrExcessFrames() {
    var matcher = StereoPairMatcher<Int>()
    for i in 0...2 { XCTAssertNil(matcher.offer(i, seconds: Double(i) / 30, lens: 0)) }
    XCTAssertNil(matcher.offer(0, seconds: 0, lens: 1))  // Outside the two-frame buffer.
    let pair = matcher.offer(2, seconds: 0.0502, lens: 1)  // Both are within 17 ms.
    XCTAssertEqual(pair?.main, 2)
    XCTAssertNil(matcher.offer(3, seconds: 0.0503, lens: 1))  // Never pair frame 1 after 2.
    XCTAssertEqual(matcher.stats.matchedTimes, 1)
  }

  func testPairingTimeoutReportsTheMostFrequentObstacle() {
    var stats = StereoPairingStats()
    stats.mainFrames = 200
    stats.ultraFrames = 200
    stats.frameRejects = 1
    stats.matchedTimes = 1
    stats.focusWaits = 140
    stats.exposureWaits = 85
    XCTAssertTrue(stats.timeoutMessage.contains("adjusting"))
    stats.focusWaits = 0
    stats.formatRejects = 100
    stats.skewRejects = 1
    XCTAssertTrue(stats.timeoutMessage.contains("format"))
    stats.frameRejects = 60
    stats.matchedTimes = 60
    XCTAssertTrue(stats.timeoutMessage.contains("lens data"))
  }

  func testSetupPairingRejectsStaleDroppedAndReusedFrames() {
    var matcher = StereoPairMatcher<String>()
    XCTAssertNil(matcher.offer("bad", seconds: .nan, lens: 0))
    XCTAssertNil(matcher.offer("old", seconds: 1, lens: 0))
    XCTAssertNil(matcher.offer("new", seconds: 1.018, lens: 1))
    XCTAssertEqual(matcher.stats.skewRejects, 1)
    let pair = matcher.offer("main", seconds: 1.033, lens: 0)
    XCTAssertEqual(pair?.main, "main")
    XCTAssertEqual(pair?.ultra, "new")
    XCTAssertNil(matcher.offer("duplicate", seconds: 1.033, lens: 0))
    XCTAssertNil(matcher.offer("later", seconds: 1.042, lens: 1))
    XCTAssertNil(matcher.offer("old", seconds: 1.032, lens: 0))
    matcher.clearPending()
    XCTAssertNil(matcher.offer("settled", seconds: 1.05, lens: 0))
    XCTAssertEqual(matcher.stats.matchedTimes, 1)
  }

  func testKnownCropAndExposureChange() throws {
    let check = StereoHandoff.verify(
      reference: frame(), current: frame(focal: 335, principal: 183, brightness: 24))
    XCTAssertTrue(check.accepted, "\(check)")
    XCTAssertLessThan(try XCTUnwrap(check.medianDriftPixels), 0.6)
    XCTAssertTrue(check.quadrantCounts.allSatisfy { $0 >= 3 })
    let data = try JSONEncoder().encode(check)
    XCTAssertTrue(try JSONDecoder().decode(StereoHandoffResult.self, from: data).accepted)
  }

  func testPanAndUnreportedCropAreNotFittedAway() {
    let start = frame()
    XCTAssertFalse(StereoHandoff.verify(reference: start, current: frame(drift: 6)).accepted)
    XCTAssertFalse(StereoHandoff.verify(reference: start, current: frame(hiddenZoom: 1.05)).accepted)
    XCTAssertFalse(StereoHandoff.verify(
      reference: start, current: frame(drift: 2), maxDriftPixels: 1).accepted)
    XCTAssertTrue(StereoHandoff.verify(
      reference: start, current: frame(drift: 1), maxDriftPixels: 2).accepted)
  }

  func testStillnessWithBlankPortraitUpperRight() {
    // A clockwise portrait preview puts the sensor's upper-left quadrant
    // at the upper right. A plain wall there does not imply camera motion.
    func partial(_ image: StereoFrame) -> StereoFrame {
      var pixels = image.luma
      for row in 0..<(image.height / 2) {
        for col in 0..<(image.width / 2) { pixels[row * image.width + col] = 100 }
      }
      return StereoFrame(width: image.width, height: image.height, luma: pixels,
        fx: image.fx, fy: image.fy, cx: image.cx, cy: image.cy, pts: image.pts)
    }
    let start = partial(frame()), end = partial(frame(brightness: 9))
    let result = StereoHandoff.verify(reference: start, current: end, maxDriftPixels: 2)
    XCTAssertEqual(result.quadrantCounts[0], 0)
    XCTAssertTrue(result.accepted, "\(result)")
    XCTAssertTrue(StereoHandoff.mainView(reference: start, current: end,
      measured: true, stable: true).accepted)
  }

  func testBlankAndRepeatedPatternCannotVerifyMount() {
    for image in [frame(blank: true), frame(tiled: true)] {
      XCTAssertFalse(StereoHandoff.verify(reference: image, current: image, maxDriftPixels: 2).accepted)
      XCTAssertFalse(StereoHandoff.mainView(reference: image, current: image,
        measured: true, stable: true).accepted)
    }
  }

  func testMalformedBuffersAndLimitsRejectSafely() {
    let image = frame()
    let truncated = StereoFrame(
      width: 384, height: 216, luma: [0], fx: 300, fy: 300,
      cx: 191.5, cy: 107.5, pts: 1)
    XCTAssertFalse(StereoHandoff.verify(reference: image, current: truncated).accepted)
    XCTAssertFalse(StereoHandoff.verify(reference: truncated, current: image).accepted)
    XCTAssertFalse(StereoHandoff.verify(
      reference: image, current: image, maxDriftPixels: .nan).accepted)
  }

  // Reuse one deterministic, low-pass filtered scene at the native resolution
  // required by the fallback for Main formats without measured intrinsics.
  private static let texture: [UInt8] = {
    let w = 1920, h = 1080
    var state: UInt32 = 42
    var pixels = [UInt8](repeating: 0, count: w * h)
    for index in pixels.indices {
      state = 1664525 &* state &+ 1013904223
      pixels[index] = UInt8(state >> 24)
    }
    var image = pixels
    for y in 1..<(h - 1) {
      for x in 1..<(w - 1) {
        let i = y * w + x
        let v = Int(pixels[i-1]) + Int(pixels[i+1]) + Int(pixels[i-w]) + Int(pixels[i+w])
        image[i] = UInt8((v + 2 * Int(pixels[i])) / 6)
      }
    }
    return image
  }()

  private func scene(x: Range<Int>, y: Range<Int>, erase: Bool = false) -> [UInt8] {
    let plain = [UInt8](repeating: 100, count: 1920 * 1080)
    var image = erase ? Self.texture : plain
    let source = erase ? plain : Self.texture
    for row in y {
      let start = row * 1920 + x.lowerBound
      let range = start..<(start + x.count)
      image[range] = source[range]
    }
    return image
  }

  private func measured(_ data: [UInt8], pts: Double = 1) -> StereoFrame {
    StereoFrame(width: 1920, height: 1080, luma: data, fx: 1369, fy: 1369,
      cx: 960.6, cy: 541.3, pts: pts)
  }

  private func high(_ data: [UInt8], focal: Double = 1355) -> StereoFrame {
    StereoFrame(width: 1920, height: 1080, luma: data, fx: focal, fy: focal, cx: 960, cy: 540, pts: 2)
  }

  func testStationaryPortraitFloorOrBlankCornerSurvivesNominalMainHandoff() {
    // In portrait, the floor occupies the right half of the sensor raster.
    let corner = scene(x: 0..<960, y: 0..<540, erase: true)
    let floor = scene(x: 960..<1920, y: 0..<1080)
    for (image, empty) in [(corner, [0]), (floor, [0, 2])] {
      let start = measured(image), end = measured(image, pts: 2)
      let still = StereoHandoff.verify(reference: start, current: end, maxDriftPixels: 2, portrait: true)
      let handoff = StereoHandoff.mainView(reference: start, current: high(image),
        measured: false, stable: true, portrait: true)
      for result in [still, handoff] {
        XCTAssertEqual(result.quadrantCounts.indices.filter { result.quadrantCounts[$0] == 0 }, empty)
        XCTAssertTrue(result.accepted, "\(result)")
        XCTAssertEqual(result.legacyCoveragePassed, false)
      }
      XCTAssertEqual(handoff.usedReferenceIntrinsics, true)
    }
  }

  // Inverse-map a physical image shift, zoom or roll while leaving both
  // intrinsics unchanged. A matcher must not fit these changes away.
  private func moved(_ image: [UInt8], dx: Double = 0, scale: Double = 1, roll: Double = 0) -> [UInt8] {
    let w = 1920, h = 1080
    let a = cos(roll) * scale, b = sin(roll) * scale
    var output = [UInt8](repeating: 100, count: w * h)
    for y in 0..<h {
      var u = 960 - 960 * a - Double(y - 540) * b + dx
      var v = 540 - 960 * b + Double(y - 540) * a
      for x in 0..<w {
        let i = Int(u.rounded()), j = Int(v.rounded())
        if i >= 0, i < w, j >= 0, j < h { output[y * w + x] = image[j * w + i] }
        u += a
        v += b
      }
    }
    return output
  }

  func testPartialPortraitFloorStillRejectsPanZoomAndRoll() {
    let floor = scene(x: 960..<1920, y: 0..<1080)
    let start = measured(floor)
    for image in [moved(floor, dx: 6), moved(floor, scale: 0.989), moved(floor, roll: 0.011)] {
      let end = measured(image, pts: 2)
      XCTAssertFalse(StereoHandoff.verify(reference: start, current: end, maxDriftPixels: 2, portrait: true).accepted)
      XCTAssertFalse(StereoHandoff.mainView(reference: start, current: end,
        measured: true, stable: true, portrait: true).accepted)
      XCTAssertFalse(StereoHandoff.mainView(reference: start, current: high(image),
        measured: false, stable: true, portrait: true).accepted)
    }
  }

  func testUpperWallAloneCannotVerifyTheHittingSurface() {
    for portrait in [true, false] {
      let wall = portrait ? scene(x: 0..<960, y: 0..<1080) : scene(x: 0..<1920, y: 0..<540)
      let result = StereoHandoff.verify(reference: measured(wall), current: measured(wall, pts: 2),
        maxDriftPixels: 2, portrait: portrait)
      XCTAssertGreaterThanOrEqual(result.matchedTiles, 16)
      XCTAssertFalse(result.accepted)
    }
  }

  func testCropWithOpposingPanOnVisibleFloor() {
    // The translation cancels zoom at the middle of the visible half.
    // Individual offsets look small even though the framing has changed.
    let floor = scene(x: 960..<1920, y: 0..<1080)
    let cropped = moved(floor, dx: 1.92, scale: 0.996)
    let result = StereoHandoff.mainView(reference: measured(floor), current: high(cropped),
      measured: false, stable: true, portrait: true)
    XCTAssertGreaterThanOrEqual(result.matchedTiles, 16)
    XCTAssertFalse(result.accepted, "\(result)")
  }

  func testNarrowStripeAndCentralClusterLackSpatialSupport() {
    // Each has sixteen distinctive tiles. A raw match count alone is unsafe.
    let stripe = scene(x: 0..<1920, y: 360..<720)
    let cluster = scene(x: 480..<1440, y: 180..<900)
    for image in [stripe, cluster] {
      let start = measured(image), end = measured(image, pts: 2)
      let still = StereoHandoff.verify(reference: start, current: end, maxDriftPixels: 2)
      XCTAssertGreaterThanOrEqual(still.matchedTiles, 16)
      XCTAssertFalse(still.accepted, "\(still)")
      XCTAssertFalse(StereoHandoff.mainView(reference: start, current: high(image),
        measured: false, stable: true).accepted)
    }
  }

  func testLandscapeMainVerifiesPixelsDespiteNominalPrincipalPointOffset() throws {
    // Landscape setup intrinsics measured on the phone. At 240 fps the
    // nominal center is 8.90 px above the measured center on the same grid.
    let image = Self.texture
    func verify(_ pixels: [UInt8], cx: Double = 955.11, cy: Double = 548.90) -> StereoHandoffResult {
      let setup = StereoFrame(width: 1920, height: 1080, luma: image, fx: 1376.7, fy: 1376.7,
        cx: cx, cy: cy, pts: 1)
      return StereoHandoff.mainView(reference: setup, current: high(pixels, focal: 1354.545),
        measured: false, stable: true, portrait: false)
    }

    let stationary = verify(image)
    XCTAssertTrue(stationary.accepted, "\(stationary)")
    XCTAssertEqual(stationary.usedReferenceIntrinsics, true)
    XCTAssertGreaterThanOrEqual(stationary.matchedTiles, 16)
    XCTAssertLessThan(try XCTUnwrap(stationary.medianDriftPixels), 0.5)

    // Both altered images must reach the landmark check and fail it.
    for pixels in [moved(image, dx: 4), moved(image, scale: 0.99)] {
      let changed = verify(pixels)
      XCTAssertEqual(changed.usedReferenceIntrinsics, true)
      XCTAssertGreaterThan(changed.texturedTiles, 0)
      XCTAssertFalse(changed.accepted, "\(changed)")
    }

    // Even identical pixels cannot rescue an offset exceeding 2% of the
    // corresponding image dimension (38.4 horizontal, 21.6 vertical).
    XCTAssertFalse(verify(image, cx: 921).accepted)
    XCTAssertFalse(verify(image, cy: 562).accepted)
  }

  func testMissingHighSpeedIntrinsicsOnUnchangedMain() {
    // The setup camera supplied intrinsics. The recording format supplied only
    // a nominal field of view, corresponding to a roughly 1% shorter focal length.
    let image = Self.texture
    let ref = measured(image)
    func matches(_ current: StereoFrame, measured: Bool = false, stable: Bool = true) -> Bool {
      StereoHandoff.mainView(reference: ref, current: current, measured: measured, stable: stable).accepted
    }
    XCTAssertTrue(matches(high(image)))
    XCTAssertFalse(matches(high(image), measured: true))
    XCTAssertFalse(matches(high(image), stable: false))
    XCTAssertFalse(matches(high(image, focal: 1100)))
    let shifted = Array(image.dropFirst(3)) + [0, 0, 0]
    XCTAssertFalse(matches(high(shifted)))
    // A real magnification change must remain visible, even if the nominal
    // field-of-view model would appear to explain it.
    XCTAssertFalse(matches(high(moved(image, scale: 1.011))))
  }
}
