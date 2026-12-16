import AVFoundation

extension StudyDetector: BurstDetector {}

/// Both the recorder and the offline comparison call these same stages. A
/// rejected network pair is discarded as a unit, including its spin patches.
enum StudyPipeline {
  static var available: Bool {
    StudyDetector.available(portrait: false) && ClubLab.available && StudySpin.available
      && StudyFlight.bundled != nil
  }

  static func options(_ setup: Calibration, fps: Int, automatic: Bool) -> StudyOptions {
    guard automatic, fps == 240, setup.foam == nil, setup.up.y > 0.7,
      abs(setup.up.x) < 0.35, let options = setup.study else { return StudyOptions() }
    return options
  }

  static func specialized(_ url: URL, setup: Calibration, driver: Bool) async throws -> Analysis? {
    guard Assets.hasDetector, setup.foam == nil, setup.up.y > 0.7,
      abs(setup.up.x) < 0.35, StudyDetector.available(portrait: false)
    else { return nil }
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("Missing camera video.")
    }
    let duration = try await asset.load(.duration).seconds
    let fps = try await track.load(.nominalFrameRate)
    guard let window = TrajectoryWindow(duration: duration, fps: fps) else { return nil }
    let detector = try StudyDetector(portrait: false, ball: setup.ball)
    var result = try await Analyzer.run(
      asset, track, setup, start: window.start, end: window.end, trajectory: detector,
      duration: duration, driver: driver)
    guard result.launch != nil else { return nil }
    result.specializedTrack = result.driverRecovery != true
    if result.specializedTrack == true {
      result.detectorName = "Angled · DenseBall + PrecisionNet"
    }
    return result
  }

  static func detect(
    _ url: URL, setup: Calibration, fps: Int, automatic: Bool, driver: Bool
  ) async throws -> Analysis {
    let choice = options(setup, fps: fps, automatic: automatic)
    if choice.detector,
      let reading = try? await specialized(url, setup: setup, driver: driver)
    { return reading }
    try Task.checkCancellation()
    var baseline = try await Analyzer.analyze(
      url, calibration: setup, impactWindow: automatic, driver: driver)
    if choice.detector { baseline.specializedTrack = false }
    return baseline
  }

  /// Called only after the recorder has rejected moved cameras and wrong-time impacts.
  static func refine(
    _ input: Analysis, url: URL, setup: Calibration, club: String, fps: Int,
    automatic: Bool, includeDelivery: Bool = false
  ) async throws -> Analysis {
    let study = options(setup, fps: fps, automatic: automatic)
    guard setup.foam == nil, fps == 240, let launch = input.launch, ClubLab.available,
      includeDelivery || study.spin || club == "Driver" else { return input }
    var result = input
    let (_, reading) = try await ClubLab.measure(
      url, setup: setup, launch: launch, club: club)
    let delivery = reading.delivery
    result.clubDelivery = delivery
    guard study.spin, setup.opticalOnly != true, input.spin?.source == .estimated,
      StudySpin.available, StudySpin.reliable(delivery) else { return result }
    let toe = await StudySpin.toeMM(
      url: url, setup: setup, launch: launch, delivery: delivery, club: club)
    if let spin = StudySpin.resolve(
      launch: launch, setup: setup, baseline: input.spin, delivery: delivery, toeMM: toe)
    {
      result.priorSpin = input.spin
      result.spin = spin
      result.toeEstimateMM = toe
    }
    return result
  }

  static func project(
    _ launch: RegulationProjection.LaunchState, optical: Bool, study: Bool
  ) -> RegulationProjection? {
    if study, let adjusted = StudyFlight.bundled?.project(launch, optical: optical) {
      return adjusted
    }
    return RegulationFlight.flight(launch, optical: optical)
  }
}
