import XCTest

@testable import SwingScope

/// Synthetic snapshots at the camera/model boundary. No camera, private model,
/// or reference label is needed to verify the recorded units and provenance.
final class SharedImpactCaptureTests: XCTestCase {
  private let launch = Launch(
    mph: 152.330371, elevation: 13.380339, direction: 0, impactSeconds: 1, medianPixelError: 0.2)
  private let optical = SpinReading(
    source: .optical, rpm: 2272.55, axisDegrees: -18.54337, reason: "Test rotation")

  private func shot(demo: Bool = false, foam: Bool = false, opticalOnly: Bool = false) -> Shot {
    var calibration = Calibration.initial
    if foam { calibration.foam = PracticeBall() }
    calibration.opticalOnly = opticalOnly
    let capture = CaptureInfo(
      fps: 240, width: 1920, height: 1080, exposure: 0.001, iso: 100,
      camera: "Synthetic", demo: demo)
    let analysis = Analysis(times: [1], track: [], launch: launch, status: "Test", spin: optical)
    return Shot(calibration: calibration, capture: capture, reference: Reference(club: "Driver"),
      analysis: analysis)
  }

  func testBehindKeepsOpticalSeparateAndFlagsLaunchOnlyDelivery() throws {
    func portrait(manual: Bool) -> PortraitAnalysis {
      PortraitAnalysis(
        clipID: UUID(), model: PortraitAnalysis.version, frame: 8, manual: manual,
        addressRefined: false, values: [107, 21, 1, 82, 26, 4, 2, -5, -7, 3, 6200, -4],
        track: [], optical: [6100, -6, 0.92], flight: nil, clubFromLaunch: false)
    }
    XCTAssertNil(SharedImpactCapture.behind(portrait(manual: true), club: "7 iron"))
    var covered = portrait(manual: false)
    covered.timingUncertain = true
    let saved = try JSONDecoder().decode(
      PortraitAnalysis.self, from: JSONEncoder().encode(covered))
    XCTAssertTrue(saved.timingUncertain == true)
    XCTAssertNil(saved.projection)
    XCTAssertNil(SharedImpactCapture.behind(saved, club: "7 iron"))
    var result = portrait(manual: false)
    let impact = try XCTUnwrap(SharedImpactCapture.behind(result, club: "7 iron"))
    XCTAssertEqual(impact.view, .behind)
    XCTAssertEqual(impact.readings[.loft]?.value, 26)
    XCTAssertEqual(impact.readings[.path]?.value, 4)
    XCTAssertEqual(impact.readings[.face]?.value, 2)
    XCTAssertEqual(impact.readings[.attack]?.value, -5)
    XCTAssertEqual(impact.readings[.lateralMM]?.value, -7)
    XCTAssertEqual(impact.readings[.heightMM]?.value, 3)
    XCTAssertEqual(impact.readings[.speed]?.source, .estimated)
    XCTAssertEqual(impact.spin?.source, .estimated)
    XCTAssertEqual(impact.spin?.rpm, 6200)
    XCTAssertEqual(impact.optical?.source, .optical)
    XCTAssertEqual(impact.optical?.rpm, 6100)
    result.clubFromLaunch = true
    let zone = try XCTUnwrap(SharedImpactCapture.behind(result, club: "7 iron"))
    XCTAssertEqual(zone.readings[.speed]?.source, .inferred)
    XCTAssertEqual(zone.readings[.heightMM]?.source, .inferred)
    XCTAssertEqual(zone.readings[.mph]?.source, .estimated)
    result.foam = shot(foam: true).analysis
    XCTAssertNil(SharedImpactCapture.behind(result, club: "7 iron"))
  }

  func testTrailPreservesTrackErrorsOpticalAndFrozenLaunchAcrossSave() throws {
    var item = shot()
    let input = try XCTUnwrap(item.analysis)
    let club = ClubLab.Reading(
      speed: 106, path: 0, attack: 3, speedError: 4.5, pathError: 1.25, attackError: 2,
      count: 8, refit: nil)
    item.analysis = StudyPipeline.trail(input, setup: item.calibration, club: "Driver",
      reading: club, contact: TrailContact(lateralMM: 10, heightMM: 0))
    let original = try XCTUnwrap(item.launchForPlay)
    item.sharedImpact = SharedImpactCapture.horizontal(item)
    item.reference.club = "PW"
    let decoded = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(item))
    let impact = try XCTUnwrap(decoded.sharedImpact)
    XCTAssertEqual(decoded.launchForPlay, original)
    XCTAssertEqual(impact.club, "Driver")
    XCTAssertEqual(impact.view, .trail)
    XCTAssertEqual(impact.spin, optical)
    XCTAssertEqual(impact.readings[.mph]?.value, launch.mph)
    XCTAssertEqual(impact.readings[.speed]?.errorScale, 4.5)
    XCTAssertEqual(impact.readings[.path]?.errorScale, 1.25)
    XCTAssertEqual(impact.readings[.attack]?.errorScale, 2)
    XCTAssertEqual(impact.readings[.lateralMM]?.source, .tracked)
    XCTAssertEqual(impact.readings[.heightMM]?.value, 0)
    XCTAssertEqual(impact.readings[.face]?.source, .inferred)
  }

  func testLeadKeepsProjectedEdgeAndCloseKeepsOnlySupportedMotion() throws {
    var item = shot()
    item.impactClub = "Driver"
    item.reference.club = "PW"
    item.impactCamera = .lead
    item.analysis?.horizontalDelivery = HorizontalDelivery.fit(
      launch: launch, club: "Driver", speed: 106, path: 0, attack: nil, face: -2.4,
      loft: nil, lateralMM: 10, heightMM: nil, source: "Lead")
    let lead = try XCTUnwrap(SharedImpactCapture.horizontal(item))
    XCTAssertEqual(lead.view, .lead)
    XCTAssertEqual(lead.club, "Driver")
    XCTAssertEqual(lead.readings[.path]?.source, .tracked)
    XCTAssertEqual(lead.readings[.face]?.source, .projected)
    XCTAssertEqual(lead.readings[.lateralMM]?.source, .projected)
    XCTAssertNil(lead.readings[.heightMM])

    item.impactCamera = .closeTrail
    item.analysis?.spin = .none("Unable to estimate spin")
    item.analysis?.horizontalDelivery = HorizontalDelivery.fit(
      launch: launch, club: "Driver", speed: 106, path: 0, attack: nil, face: -2.4,
      loft: 15, lateralMM: 10, heightMM: nil, source: "Close")
    let mask = [false, true, false, true, false, true, false, false]
    let close = try XCTUnwrap(SharedImpactCapture.horizontal(item, closeMotion: mask))
    XCTAssertEqual(close.view, .close)
    XCTAssertEqual(close.readings[.speed]?.source, .inferred)
    XCTAssertEqual(close.readings[.path]?.source, .estimated)
    XCTAssertEqual(close.readings[.face]?.source, .inferred)
    XCTAssertEqual(close.readings[.loft]?.source, .estimated)
    XCTAssertEqual(close.readings[.lateralMM]?.source, .estimated)
    XCTAssertNil(close.readings[.heightMM])
    XCTAssertNil(item.launchForPlay)
  }

  func testOpticalAssistedOffsetsRemainInferred() throws {
    var item = shot()
    let input = try XCTUnwrap(item.analysis)
    let club = ClubLab.Reading(
      speed: 106, path: 0, attack: 3, speedError: 4, pathError: 1, attackError: 1,
      count: 8, refit: nil)
    item.analysis = StudyPipeline.trail(input, setup: item.calibration, club: "Driver",
      reading: club, contact: nil)
    let impact = try XCTUnwrap(SharedImpactCapture.horizontal(item))
    XCTAssertEqual(impact.readings[.lateralMM]?.source, .inferred)
    XCTAssertEqual(impact.readings[.attack]?.source, .estimated)
    XCTAssertEqual(impact.spin, optical)
  }

  func testPartialTrackAndUnknownClubDoNotInventEvidence() throws {
    var item = shot()
    item.analysis?.recordClub(.init(
      speed: 106, path: 0, attack: 3, speedError: 3, pathError: 7, attackError: 2,
      count: 8, refit: nil))
    let trail = try XCTUnwrap(SharedImpactCapture.horizontal(item))
    XCTAssertEqual(trail.readings[.speed]?.value, 106)
    XCTAssertNil(trail.readings[.path])
    XCTAssertNil(trail.readings[.attack])

    item.impactCamera = .lead
    item.impactClub = ""
    let unselected = try XCTUnwrap(SharedImpactCapture.horizontal(item))
    XCTAssertEqual(unselected.club, "")
    XCTAssertNil(unselected.readings[.speed])
    XCTAssertNil(unselected.candidate)
  }

  func testSavedCandidateCannotChangeAnAcceptedStrokeOrSupplyMissingSpin() throws {
    var item = shot()
    let original = try XCTUnwrap(item.launchForPlay)
    let captured = try XCTUnwrap(SharedImpactCapture.horizontal(item))
    let prediction = SharedImpact.Prediction(
      delivery: [.speed: 105, .path: 1, .attack: 3, .face: 2, .loft: 16,
        .lateralMM: -5, .heightMM: 1],
      rpm: 3300, axis: 11)
    item.sharedImpact = SharedImpact(
      view: captured.view, club: captured.club, readings: captured.readings, spin: captured.spin,
      optical: captured.optical, modelID: String(repeating: "a", count: 64),
      candidate: prediction, reason: "")
    item.game = GameStroke(
      id: item.id, source: .capture, hole: 1, stroke: 1, club: "Driver",
      launch: original, aim: 0, wind: 0, bearing: 0, start: [0, 0], first: [200, -4],
      end: [209, -4], lie: "fairway", land: "fairway", penalty: false, putts: nil,
      picked: false, remaining: 70, carry: 200, total: 209, peak: 23, hang: 5, time: 6,
      trace: [[0, 0, 0, 0], [6, 209, -4, 0]])
    var saved = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(item))
    XCTAssertEqual(saved.sharedImpact?.candidate, prediction)
    XCTAssertNotEqual(saved.sharedImpact?.candidate?.rpm, original.spin)
    XCTAssertEqual(saved.game?.launch, original)
    XCTAssertEqual(saved.launchForPlay, original)
    saved.game = nil
    saved.analysis?.spin = .none("No reading")
    XCTAssertNil(saved.launchForPlay)
  }

  func testNoReadFoamDemoAndLegacyHaveNoComparison() throws {
    XCTAssertNil(SharedImpactCapture.horizontal(shot(foam: true)))
    XCTAssertNil(SharedImpactCapture.horizontal(shot(demo: true)))
    var item = shot()
    let data = try JSONEncoder().encode(item)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("sharedImpact"))
    let legacy = try JSONDecoder().decode(Shot.self, from: data)
    XCTAssertNil(legacy.sharedImpact)
    XCTAssertEqual(legacy.launchForPlay, item.launchForPlay)
    item.analysis?.launch = nil
    XCTAssertNil(SharedImpactCapture.horizontal(item))
    var blocked = shot(opticalOnly: true)
    blocked.analysis?.spin = .none("No optical reading")
    let partial = try XCTUnwrap(SharedImpactCapture.horizontal(blocked))
    XCTAssertNil(partial.candidate)
    XCTAssertNil(blocked.launchForPlay)
  }

  func testBehindCoverageAndAxisEvidenceVaryIndependently() throws {
    var portrait = PortraitAnalysis(
      clipID: UUID(), model: PortraitAnalysis.version, frame: 8, manual: false,
      addressRefined: true, values: [107, 21, 1, 82, 26, 4, 2, -5, -7, 3, 6200, -4],
      track: [[6, 1, 20, 10, 0.99], [7, 3, 15, 10, 0.98], [8, 4, 10, 9, 0.98]],
      optical: nil, flight: nil, clubFromLaunch: false, fitErrorPixels: 0.2,
      ballPixelErrors: SIMD3(0.1, 0.1, 0.2), visibleClubFrames: 8)
    func weights() throws -> [SharedImpact.Field: Double] {
      try XCTUnwrap(SharedImpactCapture.behind(portrait, club: "7 iron")).readings
        .compactMapValues(\.confidence)
    }
    let clear = try weights()
    portrait.ballPixelErrors?.x = 1.5
    portrait.visibleClubFrames = 3
    let obscured = try weights()
    XCTAssertLessThan(try XCTUnwrap(obscured[.direction]), try XCTUnwrap(clear[.direction]))
    XCTAssertEqual(obscured[.elevation], clear[.elevation])
    XCTAssertLessThan(try XCTUnwrap(obscured[.face]), try XCTUnwrap(clear[.face]))
    portrait.visibleClubFrames = 0
    XCTAssertNil(try weights()[.speed])
    portrait.visibleClubFrames = 6
    portrait.clubFromLaunch = true
    XCTAssertNil(try weights()[.face])
  }

  func testTrailTrackGapsAndDisagreeingStrikeAxesPersist() throws {
    var item = shot()
    var input = try XCTUnwrap(item.analysis)
    input.track = (0..<6).map { i in
      Detection(pixel: Pixel(240, Double(300 - 12 * i)), diameter: 11,
        time: 1 + Double(i) / 240, probability: 0.98, pixelErrors: SIMD3(0.1, 0.2, 0.3))
    }
    let club = ClubLab.Reading(speed: 106, path: 0, attack: 3, speedError: 1,
      pathError: 1, attackError: 2, count: 9, refit: nil)
    func capture(_ shift: Double) throws -> SharedImpact {
      let samples = [-14, -10, -6, 6, 10, 14].map { ms in
        TrailContact.Sample(seconds: Double(ms) / 1000, offset: SIMD2(ms < 0 ? 10 : 10 + shift, 0))
      }
      let contact = try XCTUnwrap(TrailContact.resolve(samples))
      item.analysis = StudyPipeline.trail(input, setup: item.calibration, club: "Driver",
        reading: club, contact: contact)
      return try XCTUnwrap(SharedImpactCapture.horizontal(item))
    }
    let strong = try capture(0)
    input.track.remove(at: 2)
    let weaker = try capture(7)
    for field in [SharedImpact.Field.mph, .direction, .lateralMM] {
      XCTAssertLessThan(try XCTUnwrap(weaker.readings[field]?.confidence),
        try XCTUnwrap(strong.readings[field]?.confidence))
    }
    XCTAssertEqual(weaker.readings[.heightMM], strong.readings[.heightMM])
    XCTAssertNil(weaker.readings[.face]?.confidence)
    item.sharedImpact = weaker
    let saved = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(item))
    XCTAssertEqual(saved.sharedImpact, weaker)
    XCTAssertEqual(saved.analysis?.track.first?.pixelErrors, SIMD3(0.1, 0.2, 0.3))
    let old = Detection(pixel: Pixel(10, 20), diameter: 10, time: 1, probability: 0.9)
    let data = try JSONEncoder().encode(old)
    XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("pixelErrors"))
    XCTAssertNil(try JSONDecoder().decode(Detection.self, from: data).pixelErrors)
  }

  func testLeadEdgeSupportAndCloseSilhouetteAgreementAreFieldSpecific() throws {
    let points = (0..<5).map { i in
      StrikeSample(x: Double(i * 40), y: 220, diameter: 30, time: Double(i) / 240)
    }
    var head = StrikeClub(speedMPS: 40, pathDeg: 1, faceDeg: 1, lateralMM: 5, points: points)
    head.edgeFit = .init(alongRMS: 0.001, crossRMS: 0.001, angleRMS: 0.001, normals: 5)
    let clear = SharedImpactCapture.clubQuality(head, close: nil, fps: 240)
    head.edgeFit = .init(alongRMS: 0.001, crossRMS: 0.004, angleRMS: 0.03, normals: 3)
    let noisy = SharedImpactCapture.clubQuality(head, close: nil, fps: 240)
    XCTAssertEqual(clear[.speed], noisy[.speed])
    for field in [SharedImpact.Field.face, .path, .lateralMM] {
      XCTAssertLessThan(try XCTUnwrap(noisy[field]), try XCTUnwrap(clear[field]))
    }
    head.edgeFit = nil
    var values = [Double](repeating: 0, count: 28)
    values[16] = 0.09
    values[26] = 0.09
    values[17] = 0.05
    values[27] = 0.05
    func quality() -> [SharedImpact.Field: Double] {
      SharedImpactCapture.clubQuality(head, close: TrailImpact(values: values, points: points), fps: 240)
    }
    let before = quality()
    values[22] = 0.04 // toe extrapolation after contact, in metres
    let after = quality()
    XCTAssertLessThan(try XCTUnwrap(after[.lateralMM]), try XCTUnwrap(before[.lateralMM]))
    XCTAssertEqual(before[.heightMM], after[.heightMM])
    XCTAssertEqual(before[.speed], after[.speed])
  }

  func testCaptureUsesFrozenSharedSpinAndKeepsCameraReadings() throws {
    let model = try XCTUnwrap(SharedImpact.Model.load(SharedImpactTests.fixture(version: 2)))
    let data = try JSONSerialization.data(withJSONObject: [
      "version": 1, "modelID": String(repeating: "b", count: 64),
      "samples": Array(repeating: [0, 2, -4, 0, 18, 0.75, 6], count: 12),
    ])
    let profile = try XCTUnwrap(IronCalibration.load(data))
    let measured = Launch(mph: 108, elevation: 18, direction: 0, impactSeconds: 1, medianPixelError: 0.5)
    let spin = SpinReading(source: .estimated, rpm: 4900, axisDegrees: -2, reason: "Camera")
    let raw = RegulationProjection.LaunchState(mph: 108, elevation: 18, direction: 0, rpm: 4900, axis: -2)
    for view in [SharedImpact.View.trail, .lead, .behind] {
      if view == .behind && (try? PortraitAnalysis.flightCoefficients()) == nil { continue }
      var item = shot()
      item.reference.club = "7 iron"
      item.analysis = Analysis(times: [1], track: [], launch: measured, status: "Test", spin: spin)
      item.rangeFlight = try XCTUnwrap(RegulationFlight.flight(raw, optical: false))
      if view == .lead {
        item.impactClub = "7 iron"
        item.impactCamera = .lead
      }
      if view == .behind {
        item.portraitClipID = item.id
        item.analysis = nil
      }
      item.sharedImpact = SharedImpact.analyze(view: view, club: "7 iron", readings: [
        .mph: .init(108, .tracked), .elevation: .init(18, .tracked), .direction: .init(0, .tracked),
        .speed: .init(80, .estimated), .path: .init(0, .estimated), .attack: .init(-4, .estimated),
        .face: .init(0, .estimated), .loft: .init(24, .estimated), .heightMM: .init(0, .tracked),
        .lateralMM: .init(0, .tracked),
      ], spin: spin, model: model)
      let before = try XCTUnwrap(item.launchForPlay)
      item.applySharedFlight(model: model, calibration: nil)
      XCTAssertEqual(item.launchForPlay, before)
      XCTAssertNil(item.sharedImpact?.selected)
      var unscored = item
      unscored.rangeFlight = nil
      unscored.applySharedFlight(model: model, calibration: profile)
      XCTAssertNil(unscored.sharedImpact?.selected)
      item.applySharedFlight(model: model, calibration: profile)
      let selected = try XCTUnwrap(item.sharedImpact?.selected?.prediction)
      item.reference.club = "PW"
      item.applySharedFlight(model: nil, calibration: nil)
      let saved = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(item))
      let play = try XCTUnwrap(saved.launchForPlay)
      XCTAssertEqual(saved.sharedImpact?.spin, spin)
      if view != .behind { XCTAssertEqual(saved.analysis?.spin, spin) }
      XCTAssertEqual([play.speed, play.loft, play.direction], [before.speed, before.loft, before.direction])
      XCTAssertNotEqual(play.spin, before.spin)
      XCTAssertEqual(play.spin, selected.rpm)
      XCTAssertEqual(saved.rangeFlight?.launch.axis, play.axis)
      XCTAssertEqual(ImpactReading.review(saved)?.spin, play.spin)
      XCTAssertEqual(ImpactReading.review(saved)?.club, "7 iron")
      XCTAssertEqual(ImpactReading.review(saved)?.strikeHeight, selected.delivery[.heightMM])
      item.rangeFlight = RegulationFlight.flight(raw, optical: false)
      XCTAssertNil(item.launchForPlay)
    }
  }
}
