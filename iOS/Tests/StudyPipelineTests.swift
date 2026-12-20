import XCTest

@testable import SwingScope

final class StudyPipelineTests: XCTestCase {
  private let all = StudyOptions(detector: true, spin: true, flight: true)

  func testStudyEligibilityAndLegacySetup() throws {
    var setup = Calibration.initial
    setup.up = V3(0, 0.915, -0.40)
    let data = try JSONEncoder().encode(setup)
    setup = try JSONDecoder().decode(Calibration.self, from: data)
    XCTAssertNil(setup.study)
    XCTAssertFalse(StudyPipeline.options(setup, fps: 240, automatic: true).enabled)
    setup.study = all
    let saved = try JSONDecoder().decode(Calibration.self, from: JSONEncoder().encode(setup))
    XCTAssertEqual(StudyPipeline.options(saved, fps: 240, automatic: true), all)
    XCTAssertFalse(StudyPipeline.options(saved, fps: 240, automatic: false).enabled)
    XCTAssertFalse(StudyPipeline.options(saved, fps: 120, automatic: true).enabled)
    setup.up = V3(-1, 0, 0)
    XCTAssertFalse(StudyPipeline.options(setup, fps: 240, automatic: true).enabled)
    setup = saved
    setup.foam = PracticeBall()
    XCTAssertFalse(StudyPipeline.options(setup, fps: 240, automatic: true).enabled)
  }

  @MainActor func testProfileIsExplicitAndCapturedByValue() throws {
    let name = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    defaults.set("Regulation", forKey: "SwingScope.practiceBall")
    let state = Session()
    XCTAssertNil(Session.liveSetup(defaults: defaults).study)
    state.demo = false
    state.phase = .setup
    state.setStudy(all, defaults: defaults)
    let snapshot = Session.liveSetup(defaults: defaults)
    XCTAssertEqual(snapshot.study, StudyPipeline.available ? all : nil)
    state.setStudy(StudyOptions(), defaults: defaults)
    XCTAssertNil(Session.liveSetup(defaults: defaults).study)
    XCTAssertEqual(snapshot.study, StudyPipeline.available ? all : nil)
  }

  func testFlightChoicePreservesOpticalSourceAndRegularDefault() throws {
    let l = RegulationProjection.LaunchState(mph: 100, elevation: 20, direction: 1, rpm: 3500, axis: 5)
    let saved = try XCTUnwrap(StudyPipeline.project(l, optical: true, study: false))
    let candidate = try XCTUnwrap(StudyPipeline.project(l, optical: true, study: true))
    XCTAssertTrue(saved.usedOpticalSpin && candidate.usedOpticalSpin)
    XCTAssertEqual(saved.modelVersion, 0)
    XCTAssertEqual(candidate.modelVersion, StudyFlight.bundled == nil ? 0 : StudyFlight.version)
    XCTAssertEqual(saved.points, RegulationFlight.flight(l, optical: true)?.points)
  }

  func testFullSwingRejectsGapsAndPartialBursts() {
    var times = (0..<25).map { Double($0) / 240 }
    XCTAssertEqual(StudyReview.window(times, at: 6), 0...15)
    XCTAssertNil(StudyReview.window(times, at: 5))
    XCTAssertNil(StudyReview.window(times, at: 16))
    times[14] += 0.002
    XCTAssertNil(StudyReview.window(times, at: 6))
  }

  func testExperimentCanLoadTheTwoDifferentModelPairs() throws {
    guard StudyPipeline.available else { throw XCTSkip("Optional study kit absent.") }
    for portrait in [true, false] {
      let detector = try StudyDetector(portrait: portrait, ball: Pixel(460, 320))
      let hits = try detector.candidates(gray: .init(repeating: 32, count: 464 * 192))
      XCTAssertTrue(hits.flatMap { $0 }.allSatisfy(\.isFinite))
    }
    XCTAssertTrue(StudySpin.available)
    XCTAssertNotNil(StudyFlight.bundled)
  }
}

#if targetEnvironment(simulator)
extension StudyPipelineTests {
  func testOptionalNativeReplays() async throws {
    struct Case: Decodable {
      let id: Int
      let club: String
      let calibration: Calibration
      let mph: Double?
      let carry: Double?
      let network, spin: Bool
    }
    let dir = URL.cachesDirectory.appendingPathComponent("StudyReplay-v2")
    let file = dir.appendingPathComponent("cases.json")
    guard FileManager.default.fileExists(atPath: file.path), StudyPipeline.available else {
      throw XCTSkip("Optional simulator replay fixtures absent.")
    }
    let samples = try JSONDecoder().decode([Case].self, from: Data(contentsOf: file))
    XCTAssertFalse(samples.isEmpty)
    for sample in samples {
      let url = dir.appendingPathComponent("\(sample.id).mov")
      var setup = sample.calibration
      setup.study = all
      let raw = try await StudyPipeline.detect(
        url, setup: setup, fps: 240, automatic: true, driver: sample.club == "Driver")
      let result = (try? await StudyPipeline.refine(
        raw, url: url, setup: setup, club: sample.club, fps: 240, automatic: true)) ?? raw
      XCTAssertEqual(result.specializedTrack == true, sample.network)
      XCTAssertEqual(result.priorSpin != nil, sample.spin)
      // The regular RGB model uses .all and pixel conversion can differ
      // between platforms. A fallback must reproduce this platform's entire
      // regular pass. Keep independent reference checks for the new networks.
      var expectedCarry = sample.carry
      if !sample.network {
        setup.study = nil
        let regular = try await Analyzer.analyze(
          url, calibration: setup, impactWindow: true, driver: sample.club == "Driver")
        XCTAssertEqual(regular.detectorName, raw.detectorName)
        XCTAssertEqual(regular.launch?.mph, raw.launch?.mph)
        XCTAssertEqual(regular.launch?.elevation, raw.launch?.elevation)
        XCTAssertEqual(regular.launch?.direction, raw.launch?.direction)
        XCTAssertEqual(regular.spin, raw.spin)
        XCTAssertEqual(regular.launch != nil, sample.mph != nil)
        if !sample.spin, let l = regular.launch, let rpm = regular.spin?.rpm,
          let axis = regular.spin?.axisDegrees {
          let profile = try XCTUnwrap(StudyFlight.bundled)
          let check = try XCTUnwrap(RegulationFlight.flight(
            .init(mph: l.mph, elevation: l.elevation, direction: l.direction, rpm: rpm, axis: axis),
            optical: regular.spin?.source == .optical, coefficients: profile.coefficients))
          XCTAssertNotNil(sample.carry)
          expectedCarry = check.carryYards
        }
      } else {
        let expected = try XCTUnwrap(sample.mph)
        XCTAssertEqual(try XCTUnwrap(result.launch?.mph), expected, accuracy: 0.1)
      }
      if let carry = expectedCarry {
        let l = try XCTUnwrap(result.launch)
        let rpm = try XCTUnwrap(result.spin?.rpm)
        let axis = try XCTUnwrap(result.spin?.axisDegrees)
        let flight = try XCTUnwrap(StudyPipeline.project(
          .init(mph: l.mph, elevation: l.elevation, direction: l.direction, rpm: rpm, axis: axis),
          optical: result.spin?.source == .optical, study: true))
        XCTAssertEqual(flight.modelVersion, StudyFlight.version)
        XCTAssertEqual(flight.engine, "Dimple engine v1")
        XCTAssertEqual(flight.carryYards, carry, accuracy: 0.2)
      } else { XCTAssertNil(result.spin?.rpm) }
    }
  }

  @MainActor func testOptionalUprightVideoReview() async throws {
    let clips = FullSwingClip.recent().filter {
      $0.capture.camera == "Synthetic preview" && $0.automatic == nil
    }
    guard let clip = clips.first, StudyReview.supported(clip) else {
      throw XCTSkip("Optional portrait preview absent.")
    }
    let interval = try XCTUnwrap(StudyReview.window(clip.clock?.seconds ?? [], at: 480))
    let hits = try await StudyReview.read(clip, range: interval)
    XCTAssertEqual(hits.count, 16)
    XCTAssertFalse(hits.values.flatMap { $0 }.isEmpty)
  }
}
#endif
