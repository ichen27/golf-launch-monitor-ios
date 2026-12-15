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
