import AVFoundation

extension StudyDetector: BurstDetector {}

extension Analysis {
  mutating func recordClub(_ reading: ClubLab.Reading) {
    clubDelivery = reading.delivery
    clubPathError = reading.hasSupportedAngles ? reading.pathError : nil
    clubAttackError = reading.hasSupportedAngles ? reading.attackError : nil
  }
}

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

  static func supportsRTX(_ setup: Calibration, fps: Int) -> Bool {
    fps == 240 && setup.foam == nil && setup.study?.enabled != true
      && setup.up.y > 0.7 && abs(setup.up.x) < 0.35
  }

  static func detect(
    _ url: URL, setup: Calibration, fps: Int, automatic: Bool, driver: Bool, rtx: Bool = false
  ) async throws -> Analysis {
    let choice = options(setup, fps: fps, automatic: automatic)
    if choice.detector,
      let reading = try? await specialized(url, setup: setup, driver: driver)
    { return reading }
    try Task.checkCancellation()
    var baseline = try await Analyzer.analyze(
      url, calibration: setup, impactWindow: automatic, driver: driver,
      rtx: rtx && supportsRTX(setup, fps: fps))
    if choice.detector { baseline.specializedTrack = false }
    return baseline
  }

  /// Called only after the recorder has rejected moved cameras and wrong-time impacts.
  static func refine(
    _ input: Analysis, url: URL, setup: Calibration, club: String, fps: Int,
    automatic: Bool, demo: Bool = false, slowShutter: Bool = false,
    includeDelivery: Bool = false
  ) async throws -> Analysis {
    let study = options(setup, fps: fps, automatic: automatic)
    // Study options retain their frozen control path. Normal regulation shots
    // use the same pre-impact model in manual, Auto, Shot Lab and game capture.
    let standard = !demo && !study.enabled
    guard setup.foam == nil, fps == 240, let launch = input.launch, ClubLab.available,
      standard || includeDelivery || study.spin || club == "Driver" else { return input }
    let (_, reading) = try await ClubLab.measure(
      url, setup: setup, launch: launch, club: club)
    let delivery = reading.delivery
    if standard {
      guard StudySpin.reliable(delivery), reading.hasSupportedAngles else {
        return trail(input, setup: setup, club: club, reading: reading, contact: nil)
      }
      // Motion around contact is independent of both the optical spin ranker
      // and the optional study forest. Losing the silhouette leaves the
      // pre-impact track available, with the missing offsets left unknown.
      let contact = slowShutter ? nil : await TrailContact.estimate(
        url: url, setup: setup, launch: launch, club: club, delivery: delivery)
      return trail(input, setup: setup, club: club, reading: reading, contact: contact)
    }
    var result = input
    result.recordClub(reading)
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

  /// Apply one frozen club reading without changing the original ball fit.
  /// Save the proposed correction for review only. Flight uses the original spin.
  static func trail(
    _ input: Analysis, setup: Calibration, club: String, reading: ClubLab.Reading,
    contact: TrailContact?
  ) -> Analysis {
    guard setup.foam == nil, let launch = input.launch, StudySpin.reliable(reading.delivery)
    else { return input }
    var result = input
    guard reading.hasSupportedAngles else {
      result.partialClubMPH = reading.speed
      result.partialClubErrorMPH = reading.speedError
      return result
    }
    result.recordClub(reading)
    if club == "7 iron", let cue = contact?.ironEvidence {
      result.ironSpeedMPH = cue.speed
      result.ironLateralMM = cue.lateralMM
      result.ironHeightMM = cue.heightMM
    }
    guard let fit = HorizontalDelivery.fit(
      launch: launch, club: club, speed: reading.speed, path: reading.path,
      attack: reading.attack, face: nil, loft: nil, lateralMM: contact?.lateralMM,
      heightMM: contact?.heightMM, source: contact?.source ?? "Trail · pre-impact club track.",
      opticalSpin: input.spin?.source == .optical ? input.spin : nil)
    else { return result }
    result.horizontalDelivery = fit
    result.contactDisagreementMM = contact?.disagreementMM
    // Keep optical results, abstentions and any previous correction intact.
    guard setup.opticalOnly != true, input.priorSpin == nil, input.spin?.source == .estimated,
      let spin = fit.adjustedSpin(launch: launch, club: club, baseline: input.spin)
    else { return result }
    result.diagnosticSpin = spin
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
