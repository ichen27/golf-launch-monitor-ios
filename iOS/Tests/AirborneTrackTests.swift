import XCTest
import simd

@testable import SwingScope

final class AirborneTrackTests: XCTestCase {
  private let camera = SwingSpace(fx: 683, fy: 686, cx: 475.5, cy: 272.5,
    up: V3(0, 1, 0), height: 0.721335, origin: V3(0.04, -0.721335, 2.9),
    radius: 0.021335, forward: nil, rest: V3(0.04, -0.7, 2.9))

  // Two observations at rest, a missing frame and slight cadence jitter.
  private let times = [-0.012, -0.006, 0, 0.0041, 0.0084, 0.0166, 0.0209,
    0.025, 0.0291, 0.0334, 0.0376, 0.0417]
  private let impact = -0.00345

  private func position(_ velocity: V3, at t: Double) -> V3 {
    let dt = max(0, t - impact)
    return camera.rest + velocity * dt - V3(0, 4.903325 * dt * dt, 0)
  }

  private func track(_ velocity: V3, sizes: Bool = true, extra: [Double] = []) -> [SwingObservation] {
    (times + extra).map { time in
      let p = position(velocity, at: time)
      // Render independently from SwingSpace's projection.
      let pixel = Pixel(475.5 + 683 * p.x / p.z, 272.5 - 686 * p.y / p.z)
      let d = 0.04267 * sqrt(683.0 * 686.0) / p.z
      return SwingObservation(time: time, pixel: pixel, confidence: 0.95, diameter: sizes ? d : nil)
    }
  }

  func testFitsTimeAndReprojectsAfterGapsWithoutAimOrDiameter() throws {
    let v = V3(7, 12, 39)
    let data = track(v, sizes: false)
    let fit = try XCTUnwrap(AirborneTrack.fit(data, in: camera))
    XCTAssertEqual(fit.impactTime, impact, accuracy: 0.00001)
    XCTAssertLessThan(simd_distance(fit.velocity, v), 0.02)
    XCTAssertEqual(fit.diameterCount, 0)
    XCTAssertEqual(fit.points.map(\.time), Array(times.dropFirst(2)))
    for point in fit.points {
      XCTAssertLessThan(simd_distance(point.position, position(v, at: point.time)), 0.001)
      let pixel = try XCTUnwrap(camera.project(point.position))
      XCTAssertLessThan(pixel.distance(point.pixel), 0.01)
    }
    XCTAssertGreaterThan(fit.velocitySigma.z, 0)
    XCTAssertGreaterThan(fit.impactSigmaSeconds, 0)
    XCTAssertNoThrow(try JSONEncoder().encode(fit))
  }

  func testLeftAndRightSideViewsKeepVelocitySign() throws {
    for across in [-29.0, 29.0] {
      let v = V3(across, 6, -4)
      let fit = try XCTUnwrap(AirborneTrack.fit(track(v), in: camera))
      XCTAssertEqual(fit.velocity.x, across, accuracy: 0.02)
      XCTAssertEqual(fit.velocity.z, -4, accuracy: 0.02)
      XCTAssertEqual(fit.diameterCount, fit.points.count)
    }
  }

  func testUprightBehindUsesCameraGravityAndCanFitAfterTimeZero() throws {
    // Native +x points down when the phone is upright. The event reference
    // here precedes actual departure, so the sample at zero stays at rest.
    let upright = SwingSpace(fx: 683, fy: 686, cx: 475.5, cy: 272.5,
      up: V3(-1, 0, 0), height: 0.9, origin: V3(0.9, -0.03, 2.8),
      radius: 0.021335, forward: V3(0, 0, 1), rest: V3(0.878665, -0.03, 2.8))
    let v = V3(-14, -4, 48)
    let data = times.map { time in
      let dt = max(0, time - 0.0018)
      let p = upright.rest + v * dt + V3(4.903325 * dt * dt, 0, 0)
      let pixel = Pixel(475.5 + 683 * p.x / p.z, 272.5 - 686 * p.y / p.z)
      return SwingObservation(time: time, pixel: pixel, confidence: 1)
    }
    let fit = try XCTUnwrap(AirborneTrack.fit(data, in: upright))
    XCTAssertEqual(fit.impactTime, 0.0018, accuracy: 0.00001)
    XCTAssertLessThan(simd_distance(fit.velocity, v), 0.02)
    XCTAssertEqual(fit.points.first?.time, times[3])
  }

  func testToleratesBlurAndDropsAnIsolatedBadCenter() throws {
    let v = V3(-7, 14, 42)
    let noisy = track(v).enumerated().map { i, sample in
      var pixel = sample.pixel
      pixel.x += 0.28 * sin(Double(i))
      pixel.y -= 0.19 * cos(Double(i))
      if i == 6 { pixel.x += 42 }
      let diameter = i == 7 ? 34 : sample.diameter
      return SwingObservation(time: sample.time, pixel: pixel,
        confidence: i == 5 ? 0.25 : 0.9, diameter: diameter)
    }
    let fit = try XCTUnwrap(AirborneTrack.fit(noisy, in: camera))
    XCTAssertFalse(fit.points.contains { $0.time == times[6] })
    XCTAssertTrue(fit.points.contains { $0.time == times[7] })
    XCTAssertLessThan(fit.diameterCount, fit.points.count)
    XCTAssertLessThan(simd_distance(fit.velocity, v), 2)
    XCTAssertLessThan(abs(fit.impactTime - impact), 0.0005)
    XCTAssertLessThan(fit.residualPixels, 1)
  }

  func testRejectsAmbiguousDepthEvenWithNearPerfectCenters() {
    // A tiny change of bearing over a short span has too little curvature
    // to distinguish approaching and receding paths reliably.
    let segment = Array(track(V3(3, 0.5, 1), sizes: false).prefix(7))
    XCTAssertGreaterThan(segment[2].pixel.distance(segment[6].pixel), 5)
    XCTAssertNil(AirborneTrack.fit(segment, in: camera))
  }

  func testLowConfidenceReflectsDepthSensitivityEvenWhenTheFitIsExact() throws {
    let samples = track(V3(29, 6, -4), extra: [0.0458, 0.05, 0.0542])
    let short = try XCTUnwrap(AirborneTrack.fit(Array(samples.prefix(7)), in: camera))
    let long = try XCTUnwrap(AirborneTrack.fit(samples, in: camera))
    XCTAssertLessThan(short.residualPixels, 0.01)
    XCTAssertTrue(short.lowConfidence)
    XCTAssertFalse(long.lowConfidence)
    let a = try XCTUnwrap(short.launchSigma), b = try XCTUnwrap(long.launchSigma)
    XCTAssertGreaterThan(a.directionDegrees, b.directionDegrees)
    XCTAssertLessThan(b.speedMPS, 3 * 0.44704 / 2)
    XCTAssertLessThan(b.elevationDegrees, 1.5 / 2)
    XCTAssertLessThan(b.directionDegrees, 1.5 / 2)
    let copy = try JSONDecoder().decode(AirborneTrack.self, from: JSONEncoder().encode(short))
    XCTAssertTrue(copy.lowConfidence)
  }

  func testRejectsStaticMalformedAndInsufficientMotion() {
    let pixels = times.map {
      SwingObservation(time: $0, pixel: Pixel(485, 438), confidence: 1, diameter: 10)
    }
    XCTAssertNil(AirborneTrack.fit(pixels, in: camera))
    let data = track(V3(7, 12, 39))
    XCTAssertNil(AirborneTrack.fit([], in: camera))
    XCTAssertNil(AirborneTrack.fit(Array(data.suffix(3)), in: camera))
    XCTAssertNil(AirborneTrack.fit(data + [data[5]], in: camera))
    XCTAssertNil(AirborneTrack.fit(track(V3(16, -4, 9)), in: camera))  // through the floor
    let bad = data.map {
      SwingObservation(time: $0.time, pixel: Pixel(.nan, 0), confidence: 1, diameter: nil)
    }
    XCTAssertNil(AirborneTrack.fit(bad, in: camera))
  }
}

extension AirborneTrackTests {
  func testAssessmentExplainsUnusableMotionAndStaleMount() {
    let samples = track(V3(15, 7, 35))
    let stale = SwingSpace(fx: camera.fx, fy: camera.fy, cx: camera.cx, cy: camera.cy,
      up: camera.up, height: 1.2, origin: camera.origin, radius: camera.radius,
      forward: nil, rest: camera.rest)
    XCTAssertEqual(AirborneTrack.assess(samples, in: stale).issue, .invalidCalibration)
    XCTAssertEqual(AirborneTrack.assess([], in: camera).issue, .tooFewCenters)
    XCTAssertEqual(AirborneTrack.assess(samples + [samples[2]], in: camera).issue, .timing)
    let stationary = times.map {
      SwingObservation(time: $0, pixel: samples[0].pixel, confidence: 1)
    }
    XCTAssertEqual(AirborneTrack.assess(stationary, in: camera).issue, .stationary)
    let short = AirborneTrack.assess(Array(track(V3(29, 6, -4)).prefix(7)), in: camera)
    XCTAssertNotNil(short.track)
    XCTAssertTrue(short.track?.lowConfidence == true)
    XCTAssertEqual(short.issue, short.track?.uncertainty)
    XCTAssertFalse(short.issue?.message.isEmpty ?? true)
  }

  func testPersistentSizeDisagreementIsNotAnAutomaticHeightCorrection() throws {
    let v = V3(27, 6, 3)
    let samples = track(v, extra: [0.046, 0.05, 0.054])
    let fit = try XCTUnwrap(AirborneTrack.fit(samples, in: camera))
    XCTAssertNil(fit.uncertainty)
    let shifted = samples.map {
      SwingObservation(time: $0.time, pixel: $0.pixel, confidence: $0.confidence,
        diameter: $0.diameter.map { $0 * 1.6 })
    }
    let result = AirborneTrack.assess(shifted, in: camera)
    let conflicted = try XCTUnwrap(result.track)
    XCTAssertEqual(result.issue, .scaleConflict)
    XCTAssertTrue(conflicted.lowConfidence)
    let saved = try JSONEncoder().encode(conflicted)
    let copy = try JSONDecoder().decode(AirborneTrack.self, from: saved)
    XCTAssertEqual(copy.uncertainty, .scaleConflict)
  }

  func testIndependentPredictionsCheckPrecisionAcrossAFrameGap() throws {
    let v = V3(2, 10, 35)
    let extra = [0.046, 0.05, 0.054, 0.058, 0.0625, 0.0667, 0.071, 0.075]
    let samples = track(v, sizes: false, extra: extra)
    let clean = try XCTUnwrap(AirborneTrack.fit(samples, in: camera))
    XCTAssertNil(clean.uncertainty)
    XCTAssertLessThan(simd_distance(clean.velocity, v), 0.02)
    // Each alternate exposure has a different centroid offset. Individual
    // folds look smooth but cannot predict the other fold precisely.
    let biased = samples.enumerated().map { i, sample in
      var p = sample.pixel
      p.x += (i % 2 == 0 ? 0.9 : -0.9)
      return SwingObservation(time: sample.time, pixel: p, confidence: sample.confidence)
    }
    let unstable = try XCTUnwrap(AirborneTrack.fit(biased, in: camera))
    XCTAssertGreaterThan(unstable.velocitySigma.z, 2 * clean.velocitySigma.z)
    XCTAssertTrue(unstable.lowConfidence)
  }

  func testAimSpreadBoundsIndependentTapErrorsAndScreenOrientation() throws {
    let start = Pixel(375, 425), end = Pixel(580, 384)
    let span = try XCTUnwrap(camera.aimSpread(start: start, end: end, screenEdge: false))
    let edge = try XCTUnwrap(camera.aimSpread(start: start, end: end, screenEdge: true))
    XCTAssertEqual(span, edge, accuracy: 1e-8)
    XCTAssertGreaterThan(span, 0)
    func ground(_ p: Pixel) -> V3 {
      let r = camera.ray(p)
      return r * (-camera.height / simd_dot(camera.up, r))
    }
    func shift(_ p: Pixel, _ i: Int) -> Pixel {
      let t = Double(i) * .pi / 8
      return Pixel(p.x + cos(t), p.y + sin(t))
    }
    let nominal = simd_normalize(ground(end) - ground(start))
    for i in 0..<16 {
      for j in 0..<16 {
        let shifted = simd_normalize(ground(shift(end, i)) - ground(shift(start, j)))
        let angle = acos(min(1, simd_dot(shifted, nominal))) * 180 / .pi
        XCTAssertLessThanOrEqual(angle, span)
      }
    }
    let short = try XCTUnwrap(camera.aimSpread(start: start, end: Pixel(412, 421), screenEdge: false))
    XCTAssertGreaterThan(short, span)
    let mark = try XCTUnwrap(camera.project(camera.origin))
    let origin = try XCTUnwrap(camera.aimSpread(start: nil, end: end, screenEdge: false))
    let two = try XCTUnwrap(camera.aimSpread(start: mark, end: end, screenEdge: false))
    XCTAssertLessThan(origin, two)
    XCTAssertNil(camera.aimSpread(start: start, end: start, screenEdge: false))
    XCTAssertNil(camera.aimSpread(start: start, end: Pixel(530, camera.cy), screenEdge: false))
    XCTAssertNil(camera.aimSpread(start: nil, end: Pixel(.nan, 200), screenEdge: false))
  }
}

extension AirborneTrackTests {
  private struct SweepResult {
    var attempts = 0, eligible = 0
    var errors = [[Double]](), qualified = [[Double]]()

    func report(_ label: String) {
      for (kind, rows) in [("accepted", errors), ("without warning", qualified)] {
        let passes = rows.filter { $0[0] <= 3 && $0[1] <= 1.5 && $0[2] <= 1.5 }.count
        let stats = (0..<5).map { column -> String in
          let values = rows.map { $0[column] }.sorted()
          guard !values.isEmpty else { return "n/a" }
          let p95 = Int(ceil(Double(values.count) * 0.95)) - 1
          return String(format: "%.2f/%.2f", values.reduce(0, +) / Double(values.count), values[p95])
        }
        print(label, kind, "attempts/eligible/returned/joint", attempts, eligible, rows.count, passes,
          "mean/p95 absolute speed mph, elevation deg, direction deg, time ms, RMS px", stats)
      }
    }
  }

  /// Set DIMPLE_AIRBORNE_SWEEP=1 in the test process to print paired coverage
  /// and errors. Exact mount, aim, rest and readout, ideal pinhole projections,
  /// simulated detections and one pose per view. No image or detector validation.
  /// Cases are development diagnostics, not held-out performance targets.
  func testSyntheticViewSweep() throws {
    try XCTSkipUnless(ProcessInfo.processInfo.environment["DIMPLE_AIRBORNE_SWEEP"] == "1")
    var state: UInt64 = 122130
    func uniform() -> Double {
      state = state &* 6364136223846793005 &+ 1442695040888963407
      return Double(state >> 11) / 9007199254740992
    }
    func noise() -> Double { (uniform() + uniform() + uniform() + uniform() - 2) * sqrt(3) }
    let deg = Double.pi / 180, f = 685.0, radius = 0.021335
    var results = [String: SweepResult]()
    // Height (m), pitch (deg), ground offset (m), offset along target (m).
    let mounts = [("Behind", 0.95, 8.0, 3.05, 0.0), ("Trail", 0.8, 14.0, 2.25, -0.26),
      ("Lead", 1.6, 58.0, 1.0, -0.43), ("Close", 1.2, 52.38, 0.75, 0.1)]
    for (view, h, pitch, distance, offset) in mounts {
      let a = pitch * deg, behind = view == "Behind"
      let up = behind ? V3(-cos(a), 0, -sin(a)) : V3(0, cos(a), -sin(a))
      let ground = behind ? V3(-sin(a), 0, cos(a)) : V3(0, sin(a), cos(a))
      let yaw = view == "Close" ? 19.12 * deg : 0
      let forward = behind ? ground : V3(cos(yaw), 0, 0) + ground * sin(yaw)
      let right = simd_cross(up, forward)
      let origin = behind ? ground * distance - up * h : forward * offset - right * distance - up * h
      for (nominal, loft) in [(15.0, 27.0), (28, 35), (45, 18), (66, 12)] {
        let rest = origin + up * (radius + (nominal == 66 ? 0.033 : 0))
        let space = SwingSpace(fx: f, fy: f, cx: 479.5, cy: 269.5, up: up, height: h,
          origin: origin, radius: radius, forward: forward, rest: rest)
        for _ in 0..<24 {
          let angle = (loft + (uniform() - 0.5) * 6) * deg
          let dir = (uniform() - 0.5) * 14 * deg
          let speed = nominal + (uniform() - 0.5) * 4
          let az = cos(dir) * forward + sin(dir) * right
          let v = speed * (cos(angle) * az + sin(angle) * up)
          let impact = -uniform() / 240
          var samples = [SwingObservation]()
          for frame in -2...12 {
            let pts = Double(frame) / 240 + 0.00005 * noise()
            var t = pts, pixel = Pixel(0, 0), size = 0.0
            // Simulate a 3 ms row scan and mild drag absent from the solver.
            for _ in 0..<4 {
              let dt = max(0, t - impact)
              let q = rest + v * (dt * (1 - 0.003 * speed * dt)) - up * (4.903325 * dt * dt)
              size = 2 * radius * f / q.z
              pixel = Pixel(479.5 + f * q.x / q.z, 269.5 - f * q.y / q.z)
              t = pts + (pixel.y - 269.5) * (0.003 / 540)
            }
            if frame > 0 && uniform() < 0.13 { continue }
            guard pixel.x >= size / 2, pixel.x < 960 - size / 2,
              pixel.y >= size / 2, pixel.y < 540 - size / 2 else { continue }
            pixel.x += noise() * 0.47
            pixel.y += noise() * 0.47
            let d = size + noise() * 0.85 + ((frame > 0 && uniform() < 0.1) ? 3.5 : 0)
            samples.append(SwingObservation(time: t, pixel: pixel, confidence: 0.8 + 0.2 * uniform(),
              diameter: uniform() < 0.2 ? nil : d))
          }
          // Same detections in every arm. The long window includes frame 12
          // even if jitter or row time moves it slightly beyond 50 ms.
          for ms in [23, 50] {
            let window = ms == 23 ? samples.filter { $0.time < 0.023 } : samples
            let eligible = window.filter { $0.time > impact }.count >= 4
            for useSize in [true, false] {
              let mode = "\(ms)ms " + (useSize ? "size" : "centers")
              let inputs = useSize ? window : window.map {
                SwingObservation(time: $0.time, pixel: $0.pixel, confidence: $0.confidence)
              }
              let fit = AirborneTrack.fit(inputs, in: space)
              for key in [view + " " + mode, "All " + mode] {
                results[key, default: SweepResult()].attempts += 1
                if eligible { results[key]?.eligible += 1 }
                guard let fit else { continue }
                let w = fit.velocity, length = simd_length(w)
                let elevation = asin(simd_dot(w, up) / length)
                let heading = atan2(simd_dot(w, right), simd_dot(w, forward))
                let errors = [abs(length - speed) / 0.44704, abs(elevation - angle) / deg,
                  abs(heading - dir) / deg, abs(fit.impactTime - impact) * 1000, fit.residualPixels]
                results[key]?.errors.append(errors)
                if !fit.lowConfidence { results[key]?.qualified.append(errors) }
              }
            }
          }
        }
      }
    }
    for (label, result) in results.sorted(by: { $0.key < $1.key }) {
      XCTAssertEqual(result.attempts, label.hasPrefix("All ") ? 384 : 96)
      XCTAssertFalse(result.errors.isEmpty)
      XCTAssertTrue(result.errors.joined().allSatisfy(\.isFinite))
      result.report(label)
    }
  }
}
