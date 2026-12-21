import XCTest

@testable import SwingScope

final class TrailDeliveryTests: XCTestCase {
  private let launch = Launch(
    mph: 108, elevation: 20, direction: 1, impactSeconds: 1, medianPixelError: 0.5)
  private let original = SpinReading(
    source: .estimated, rpm: 4500, axisDegrees: 1, reason: "Launch only")
  private let strike = TrailContact(lateralMM: 7, heightMM: -2)
  private var raw: Analysis {
    Analysis(times: [0.8, 1.0], track: [], launch: launch, status: "Test", spin: original)
  }

  private func reading(
    speedError: Double = 3, pathError: Double = 2, attackError: Double = 1, count: Int = 9
  ) -> ClubLab.Reading {
    .init(
      speed: 80, path: 2, attack: -4, speedError: speedError, pathError: pathError,
      attackError: attackError, count: count, refit: nil)
  }

  func testStandardIronCarriesClubAndContactThroughSavedAnalysis() throws {
    let result = StudyPipeline.trail(
      raw, setup: .initial, club: "7 iron", reading: reading(), contact: strike)
    let saved = try JSONDecoder().decode(Analysis.self, from: JSONEncoder().encode(result))
    let club = try XCTUnwrap(saved.horizontalDelivery)
    XCTAssertEqual(saved.launch?.mph, launch.mph)
    XCTAssertEqual(saved.times, raw.times)
    XCTAssertEqual(saved.clubDelivery?.count, 9)
    XCTAssertEqual(club.speed, 80)
    XCTAssertEqual(club.path, 2)
    XCTAssertEqual(club.attack, -4)
    XCTAssertEqual(club.lateralMM, 7)
    XCTAssertEqual(club.heightMM, -2)
    XCTAssertEqual(club.source, strike.source)
    XCTAssertTrue(club.inferred.contains(.face))
    XCTAssertTrue(club.inferred.contains(.loft))
    XCTAssertFalse(club.usesOpticalSpin)
    XCTAssertNil(saved.priorSpin)
    XCTAssertEqual(saved.spin?.source, .estimated)
    XCTAssertEqual(
      saved.diagnosticSpin, club.adjustedSpin(launch: launch, club: "7 iron", baseline: original))
    XCTAssertEqual(saved.spin, original)
    XCTAssertNotNil(saved.diagnosticSpin)
    XCTAssertNil(club.spin(launch: launch, club: "Driver"))
  }

  func testMissingContactDoesNotCreateCenterAndOldAnalysisStillDecodes() throws {
    let old = try JSONDecoder().decode(Analysis.self, from: JSONEncoder().encode(raw))
    XCTAssertNil(old.horizontalDelivery)
    let result = StudyPipeline.trail(
      old, setup: .initial, club: "7 iron", reading: reading(), contact: nil)
    let club = try XCTUnwrap(result.horizontalDelivery)
    XCTAssertEqual(club.speed, 80)
    XCTAssertNil(club.lateralMM)
    XCTAssertNil(club.heightMM)
    XCTAssertEqual(result.spin, original)
    XCTAssertNil(result.priorSpin)
    let unsupported = StudyPipeline.trail(
      raw, setup: .initial, club: "Unknown", reading: reading(), contact: nil)
    XCTAssertEqual(unsupported.spin, original)
    XCTAssertNil(unsupported.priorSpin)
  }

  func testOpticalSpinConstrainsDeliveryWithoutReplacement() throws {
    var input = raw
    input.spin = SpinReading(source: .optical, rpm: 4091, axisDegrees: -4.37, reason: "Dots")
    input.rotationWindows = 4
    input.strongRotationWindows = 3
    let result = StudyPipeline.trail(
      input, setup: .initial, club: "7 iron", reading: reading(), contact: strike)
    let club = try XCTUnwrap(result.horizontalDelivery)
    XCTAssertTrue(club.usesOpticalSpin)
    XCTAssertNil(club.spin(launch: launch, club: "7 iron"))
    XCTAssertEqual(result.spin, input.spin)
    XCTAssertEqual(result.rotationWindows, 4)
    XCTAssertEqual(result.strongRotationWindows, 3)
    XCTAssertNil(result.priorSpin)
  }

  func testMarkedOnlyAndOrdinaryAbstentionsArePreserved() {
    var input = raw
    input.spin = .none("No optical spin")
    var setup = Calibration.initial
    setup.opticalOnly = true
    let marked = StudyPipeline.trail(
      input, setup: setup, club: "7 iron", reading: reading(), contact: strike)
    XCTAssertNotNil(marked.horizontalDelivery)
    XCTAssertNil(marked.spin?.rpm)
    XCTAssertEqual(marked.spin, input.spin)
    XCTAssertNil(marked.priorSpin)
    setup.opticalOnly = false
    let plain = StudyPipeline.trail(
      input, setup: setup, club: "7 iron", reading: reading(), contact: strike)
    XCTAssertEqual(plain.spin, input.spin)
    XCTAssertNil(plain.priorSpin)
    XCTAssertNotNil(plain.horizontalDelivery)
  }

  func testNoRepeatedCorrectionAndNoCorrectionFromOneAxis() throws {
    let partial = TrailContact(lateralMM: 7, heightMM: nil)
    let first = StudyPipeline.trail(
      raw, setup: .initial, club: "7 iron", reading: reading(), contact: partial)
    XCTAssertEqual(first.spin, original)
    XCTAssertNil(first.priorSpin)
    let full = StudyPipeline.trail(
      raw, setup: .initial, club: "7 iron", reading: reading(), contact: strike)
    XCTAssertNil(full.priorSpin)
    let replay = StudyPipeline.trail(
      full, setup: .initial, club: "7 iron", reading: reading(), contact: strike)
    XCTAssertEqual(replay.spin, full.spin)
    XCTAssertNil(replay.priorSpin)
  }

  func testSpeedSurvivesUncertainAnglesWithoutUnlockingFlight() {
    let result = StudyPipeline.trail(
      raw, setup: .initial, club: "7 iron", reading: reading(pathError: 6), contact: strike)
    XCTAssertEqual(result.partialClubMPH, 80)
    XCTAssertEqual(result.partialClubErrorMPH, 3)
    XCTAssertNil(result.clubDelivery)
    XCTAssertNil(result.horizontalDelivery)
    XCTAssertEqual(result.spin, original)
    XCTAssertNil(result.diagnosticSpin)
  }

  func testUnreliableClubOrMissingLaunchCannotChangeSpin() {
    for weak in [
      reading(speedError: 10), reading(pathError: 6), reading(attackError: 4),
      reading(count: 4), reading(pathError: .nan),
    ] {
      let result = StudyPipeline.trail(
        raw, setup: .initial, club: "7 iron", reading: weak, contact: strike)
      XCTAssertNil(result.horizontalDelivery)
      XCTAssertEqual(result.spin, original)
      XCTAssertNil(result.priorSpin)
    }
    var input = raw
    input.launch = nil
    XCTAssertNil(
      StudyPipeline.trail(
        input, setup: .initial, club: "7 iron", reading: reading(), contact: strike
      ).clubDelivery)
    var foam = Calibration.initial
    foam.foam = PracticeBall()
    XCTAssertNil(
      StudyPipeline.trail(
        raw, setup: foam, club: "7 iron", reading: reading(), contact: strike
      ).horizontalDelivery)
  }

  func testBeforeAndAfterMustIndependentlySupportEachAxis() throws {
    let times = [-0.013, -0.009, -0.005, 0.003, 0.007, 0.011]
    func samples(_ after: SIMD2<Double>) -> [TrailContact.Sample] {
      times.map { t in
        let center = t < 0 ? SIMD2(7.0, -2.0) : after
        return TrailContact.Sample(seconds: t, offset: center + SIMD2(t * 500, t * -200))
      }
    }
    let both = samples(SIMD2(7, -2))
    let contact = try XCTUnwrap(TrailContact.resolve(both))
    XCTAssertEqual(try XCTUnwrap(contact.lateralMM), 7, accuracy: 1e-9)
    XCTAssertEqual(try XCTUnwrap(contact.heightMM), -2, accuracy: 1e-9)
    let lateralOnly = try XCTUnwrap(TrailContact.resolve(samples(SIMD2(7, 12))))
    XCTAssertNil(lateralOnly.heightMM)
    XCTAssertNotNil(lateralOnly.lateralMM)
    XCTAssertNil(TrailContact.resolve(samples(SIMD2(-7, 12))))
    XCTAssertNil(TrailContact.resolve(Array(both.dropLast())))
    XCTAssertNil(TrailContact.resolve(Array(both.reversed())))
  }

  func testCalibratedRayRecoversToeAndHighAcrossContact() throws {
    var setup = Calibration.initial
    setup.up = V3(0, 1, 0)
    setup.focal = 800
    setup.height = 0.65
    setup.ball = Pixel(470, 468)
    setup.target = Pixel(650, 395)
    let motion = try XCTUnwrap(
      TrailContact.Motion(
        pose: setup.solve(), launch: launch, delivery: reading().delivery, club: "7 iron"))
    for t in [-0.009, 0.008] {
      let expected = motion.position(t)
      let head = expected - motion.toe * 0.012 - motion.high * 0.004
      let image = setup.project(head)
      let offset = try XCTUnwrap(motion.offset(ray: setup.ray(image), at: expected))
      XCTAssertEqual(offset.x, 12, accuracy: 1e-6)
      XCTAssertEqual(offset.y, 4, accuracy: 1e-6)
      XCTAssertNil(motion.offset(ray: motion.toe, at: expected))
    }
  }

  func testLaunchForPlayUsesCalculatedSpinAndReviewOnlyNeverScores() throws {
    let capture = CaptureInfo(
      fps: 240, width: 1920, height: 1080, exposure: 0.0002, iso: 100, camera: "Test", demo: false)
    var shot = Shot(calibration: .initial, capture: capture, reference: Reference(club: "7 iron"))
    shot.analysis = StudyPipeline.trail(
      raw, setup: shot.calibration, club: shot.reference.club, reading: reading(), contact: strike)
    let game = try XCTUnwrap(shot.launchForPlay)
    XCTAssertEqual(game.spin, shot.analysis?.spin?.rpm)
    XCTAssertEqual(game.axis, shot.analysis?.spin?.axisDegrees)
    XCTAssertEqual(game.speed, launch.mph)
    for signal in [CaptureSource.manual, .uncertain, .overflow] {
      shot.sourceSignal = signal
      XCTAssertNil(shot.launchForPlay)
      XCTAssertEqual(signal.countsAsAttempt, signal == .overflow)
    }
    shot.sourceSignal = .departure
    shot.impactCamera = .lead
    XCTAssertNil(shot.launchForPlay)
  }
}

extension TrailDeliveryTests {
  func testPreImpactLipFitUpdatesSpeedOnlyOnSupportedSevenIronTrack() throws {
    var setup = Calibration.initial
    setup.up = V3(0, 1, 0)
    setup.focal = 800
    setup.height = 0.65
    setup.ball = Pixel(470, 468)
    setup.target = Pixel(650, 395)
    let pose = try setup.solve()
    let delivery = reading().delivery
    let stamps = [-0.019, -0.015, -0.011, -0.007, -0.003]
    func estimate(_ points: [TrailContact.Highlight]) -> Double? {
      TrailContact.speed(points, setup: setup, pose: pose, delivery: delivery)
    }
    let track = stamps.map { time -> TrailContact.Highlight in
      let xyz = TrailContact.lip([86, 0, -3, 1.5, 57, 0, 0], at: time, pose: pose)
      let p = setup.project(xyz)
      return .init(seconds: time, point: SIMD2(p.x, p.y) * 2 + 0.5, paired: true)
    }
    let speed = try XCTUnwrap(estimate(track))
    XCTAssertGreaterThan(speed, delivery.speed)
    XCTAssertLessThanOrEqual(speed, 86)
    XCTAssertNil(estimate(Array(track.reversed())))
    XCTAssertNil(estimate(Array(track.dropLast())))
    XCTAssertNil(estimate(Array(track.suffix(3))))
    XCTAssertNil(estimate(track.map { .init(seconds: $0.seconds, point: $0.point, paired: false) }))
    var falseGlint = track
    falseGlint[2] = .init(seconds: stamps[2], point: track[2].point + SIMD2(80, 120), paired: true)
    XCTAssertNil(estimate(falseGlint))
  }

  func testIronContourRequiresTwoSidedEvidenceAndPreservesRawDisagreement() throws {
    let times = [-0.012, -0.008, -0.004, 0.003, 0.007, 0.011]
    let ordered = times.map { TrailContact.Edge(seconds: $0, offset: 3, weight: 1) }
    let down = times.map { TrailContact.Edge(seconds: $0, offset: -2, weight: 1) }
    var contact = TrailContact(lateralMM: -5, heightMM: 2, disagreementMM: SIMD2(2, 3))
    let horizontal = try XCTUnwrap(TrailContact.strike(ordered, prior: contact.lateralMM, vertical: false))
    let height = try XCTUnwrap(TrailContact.strike(down, prior: contact.heightMM, vertical: true))
    XCTAssertTrue((-5 ... -2).contains(horizontal))
    XCTAssertGreaterThan(horizontal, -5)
    XCTAssertTrue((0..<2).contains(height))
    contact.ironEvidence = .init(speed: nil, lateralMM: horizontal, heightMM: height)
    let data = try JSONEncoder().encode(contact.ironEvidence)
    XCTAssertEqual(try JSONDecoder().decode(TrailContact.IronEvidence.self, from: data), contact.ironEvidence)
    XCTAssertEqual(contact.lateralMM, -5)
    XCTAssertEqual(contact.heightMM, 2)
    XCTAssertEqual(contact.disagreementMM, SIMD2(2, 3))
    XCTAssertNil(TrailContact.strike(ordered, prior: nil, vertical: true))
    XCTAssertNil(TrailContact.strike(ordered, prior: 17, vertical: true))
    XCTAssertNil(TrailContact.strike(Array(ordered.prefix(4)), prior: 1, vertical: false))
    let repeated = Array(repeating: ordered[0], count: 6) + Array(ordered.suffix(3))
    XCTAssertNil(TrailContact.strike(repeated, prior: 1, vertical: false))
    let sparse = times.map { TrailContact.Edge(seconds: $0, offset: 3, weight: 0.001) }
    XCTAssertNil(TrailContact.strike(sparse, prior: 1, vertical: false))
  }
}

extension TrailDeliveryTests {
  func testSevenIronSearchSeedRequiresBothSidesAndDoesNotCreateContact() throws {
    let rows = [-0.008, -0.004, 0.004, 0.008].map { t in
      TrailContact.Sample(seconds: t, offset: SIMD2(4 + 200 * t, -3 - 300 * t))
    }
    let empty = TrailContact(lateralMM: nil, heightMM: nil)
    XCTAssertNil(TrailContact.resolve(rows))
    let seed = TrailContact.contourSeed(rows, original: empty)
    XCTAssertEqual(try XCTUnwrap(seed.lateralMM), 4, accuracy: 1e-8)
    XCTAssertEqual(try XCTUnwrap(seed.heightMM), -3, accuracy: 1e-8)
    XCTAssertNil(seed.ironEvidence)
    XCTAssertNil(TrailContact.strike([], prior: seed.heightMM, vertical: true))
    let oneSide = TrailContact.contourSeed(Array(rows.dropLast()), original: empty)
    XCTAssertNil(oneSide.lateralMM)
    XCTAssertNil(oneSide.heightMM)
    let rejection = TrailContact(lateralMM: 12, heightMM: nil, disagreementMM: SIMD2(3, 8))
    let partial = TrailContact.contourSeed(rows, original: rejection)
    XCTAssertEqual(partial.lateralMM, 12)
    XCTAssertNil(partial.heightMM)
    XCTAssertEqual(partial.disagreementMM, rejection.disagreementMM)
  }

  func testIronCuesStaySeparateFromRecordedCameraAndOtherClubs() throws {
    var contact = strike
    contact.ironEvidence = .init(speed: 81, lateralMM: 4, heightMM: -1)
    let updated = StudyPipeline.trail(
      raw, setup: .initial, club: "7 iron", reading: reading(), contact: contact)
    let saved = try JSONDecoder().decode(Analysis.self, from: JSONEncoder().encode(updated))
    XCTAssertEqual(saved.ironSpeedMPH, 81)
    XCTAssertEqual(saved.ironLateralMM, 4)
    XCTAssertEqual(saved.ironHeightMM, -1)
    XCTAssertEqual(saved.clubDelivery?.speed, reading().speed)
    XCTAssertEqual(saved.horizontalDelivery?.lateralMM, strike.lateralMM)
    XCTAssertEqual(saved.horizontalDelivery?.heightMM, strike.heightMM)
    XCTAssertEqual(saved.spin, original)
    let other = StudyPipeline.trail(
      raw, setup: .initial, club: "8 iron", reading: reading(), contact: contact)
    XCTAssertNil(other.ironSpeedMPH)
    XCTAssertNil(other.ironLateralMM)
    XCTAssertNil(other.ironHeightMM)
  }
}

extension TrailDeliveryTests {
  func testIndependentLipAndSoleScanUsesSeparateApproachAndReleaseSlopes() throws {
    let rows = [-0.012, -0.008, -0.004, 0.003, 0.007, 0.011].map { t in
      TrailContact.Edge(seconds: t, offset: -6 + t * (t < 0 ? -1700 : 3000), weight: 0.7)
    }
    XCTAssertEqual(try XCTUnwrap(TrailContact.profileHeight(rows)), -6, accuracy: 1e-8)
    XCTAssertNil(TrailContact.profileHeight(Array(rows.dropFirst(2))))
    let different = rows.map { point in
      TrailContact.Edge(seconds: point.seconds,
        offset: point.offset + (point.seconds > 0 ? 13 : 0), weight: point.weight)
    }
    XCTAssertNil(TrailContact.profileHeight(different))
    let outside = rows.map {
      TrailContact.Edge(seconds: $0.seconds, offset: $0.offset - 14, weight: $0.weight)
    }
    XCTAssertNil(TrailContact.profileHeight(outside))
  }
}

extension TrailDeliveryTests {
  func testMovingBandAboveNominalHeightAndEmptyBackground() throws {
    let burst = try XCTUnwrap(StrikeBurst(ball: Pixel(450, 320)))
    let blank = [UInt8](repeating: 120, count: burst.width * burst.height)
    var band = blank
    for y in 204..<234 {
      for x in 40..<120 { band[y * burst.width + x] = 36 }
    }
    let origin = SIMD2(Double(burst.x0), Double(burst.y0))
    let upper = (5...11).map { origin + SIMD2(Double($0 * 10), 210) }
    let lower = upper.map { $0 + SIMD2(0, 30) }
    func scan(_ image: [UInt8]) -> TrailContact.Edge? {
      burst.scanHeight(.init(seconds: -0.005, image: image), background: blank, upper: upper,
        lower: lower, derivative: SIMD2(0, 1), seconds: -0.005)
    }
    // A negative offset must not alter the following candidate's sensor bounds.
    XCTAssertEqual(try XCTUnwrap(scan(band)).offset, -6, accuracy: 2)
    XCTAssertNil(scan(blank))
  }
}
