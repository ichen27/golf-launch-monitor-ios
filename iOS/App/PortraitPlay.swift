import SwiftUI

enum PortraitMode: String, CaseIterable {
  case practice = "Capture only"
  case range = "Range"
  case closest = "Closest to the Pin"
  case course = "Play a Course"
  case shotLab = "Shot Lab"

  var rendersGame: Bool { self != .practice && self != .shotLab }

  init(map: GameMap?) {
    switch map?.mode {
    case .range: self = .range
    case .closest: self = .closest
    case .course: self = .course
    case .shotLab: self = .shotLab
    case nil: self = .practice
    }
  }

  var map: GameMap? {
    switch self {
    case .practice: return nil
    case .range: return .range
    case .closest: return .closest
    case .course: return GameMap.courses.first
    case .shotLab: return .shotLab
    }
  }
}

/// One game watch requests exactly one stroke. Capturing can continue during
/// playback, but a swing taken before the next watch cannot score on a new lie.
@MainActor final class PortraitPlay: ObservableObject {
  let session: Session
  let countdown = FlightCountdown()
  @Published var mode = PortraitMode.range
  @Published private(set) var zone: PortraitZone?
  @Published private(set) var restingBall: Pixel?
  @Published private(set) var heightStatus = PortraitHeightSamples.Status.assumed
  var estimatedTee: Int? { heightStatus.teeMM }
  @Published private(set) var active = false
  @Published private(set) var armed = false
  @Published private(set) var pending = false
  @Published private(set) var saving = 0
  @Published private(set) var keeping = false
  @Published private(set) var lastKept: FullSwingClip?
  @Published private(set) var lastReview: FullSwingClip?
  @Published var keepStatus: String?
  @Published private(set) var count = 0
  @Published private(set) var reads = 0
  struct ShotSaveFailure: LocalizedError {
    let reason: String
    var errorDescription: String? { "Video saved, but the shot could not be saved. " + reason }
  }

  struct Reading {
    let id: UUID
    let speed: Double
    let carry: Double
    let side: Double
  }
  @Published private(set) var reading: Reading?
  @Published private(set) var feedback = ""
  @Published private(set) var latest: FullSwingClip?
  @Published private(set) var latestLabShot: Shot?
  // A previous read remains available for inspection, but it must never
  // appear as the result of a newer attempt, including a no-read.
  var displayedLabShot: Shot? { latestLabShot?.id == last ? latestLabShot : nil }
  @Published private(set) var problem: String?
  @Published var committing = false
  @Published var inspecting = false {
    didSet { if inspecting { needsFreshLock = true } }
  }
  @Published var reviewing = false {
    didSet { if reviewing { needsFreshLock = true } }
  }
  private var needsFreshLock = false
  @Published var rendererFailed = false
  @Published private(set) var flightID: UUID?
  @Published private(set) var missedID: UUID?
  @Published private(set) var captureFailure: String?

  var checking: Bool { candidateEligible != nil }
  var paused: Bool { inspecting || reviewing }
  private let options: GameOptions?
  @Published private(set) var reservation: UUID?

  @Published private var lowContrast = false
  // A candidate during playback cannot consume a watch that opens later.
  @Published private var candidateEligible: Bool?
  private var reply: GameReply?
  private var token = UUID()
  private var monitor: PortraitMonitor?
  private enum CaptureKind { case departure, review }
  private var capturing = [UUID: CaptureKind]()
  private var last: UUID?

  private let selectedMap: GameMap?
  var gameMap: GameMap? {
    if let selectedMap, PortraitMode(map: selectedMap) == mode { return selectedMap }
    return mode.map
  }

  init(map: GameMap? = .range, resume: RoundRecord? = nil, options: GameOptions? = nil, golferID: UUID? = nil) {
    session = Session(golferID: golferID)
    self.options = options
    session.demo = false
    selectedMap = resume?.map ?? map
    mode = PortraitMode(map: selectedMap)
    if let resume, resume.ended == nil { session.open(resume) }
  }

  var canPlay: Bool {
    guard !paused, problem == nil else { return false }
    if mode == .practice { return true }
    // A lab attempt reserves the same capture slot without a renderer watch.
    let listening = mode == .shotLab
      ? active && session.round?.mode == .shotLab : pending && !rendererFailed
    return listening && reservation == nil && !committing && session.round?.ended == nil
      && session.round?.checkpoint?.pending == nil
  }

  /// A map or saved-shot sheet overlays the same live game. Never cancel the
  /// watch. Require a fresh lock after inspection, even if the ball did not move.
  func recheckBall(_ recorder: FullSwingRecorder) {
    guard active, !paused, reservation == nil else { return }
    armed = false
    needsFreshLock = true
    lowContrast = false
    if checking { candidateEligible = false }
    monitor?.setClub(recorder.selection)
  }

  func landed() { flightID = nil }

  func keepRecent() {
    guard active, !keeping, let monitor else { return }
    keepStatus = nil
    keeping = true
    monitor.keepRecent()
  }

  var finishingSwing: Bool { committing || reservation != nil || saving > 0 }
  // A golfer can choose the first club before the renderer asks for a shot.
  // Never change equipment while a swing or a scoring decision is pending.
  var canChangeClub: Bool {
    active && !paused && !checking && !finishingSwing && flightID == nil && countdown.remaining == 0
      && session.round?.ended == nil && session.round?.checkpoint?.pending == nil
  }

  // A setup warning changes guidance only. Keep capturing video and let
  // the normal analysis gates decide whether a shot can be scored.
  var checkHeight: Bool { armed && heightStatus == .checkHeight }
  var waitingForHeight: Bool { armed && heightStatus == .sampling }
  var readyToSwing: Bool { armed && !checkHeight && !waitingForHeight && canPlay }

  func reviewHeight(_ recorder: FullSwingRecorder) {
    // Claim the same frame boundary as a club change. A cover may have
    // started on the camera queue before the UI received its event.
    guard checkHeight, canChangeClub, monitor?.setClub(recorder.selection) == true else { return }
    pause(recorder)
  }

  var message: String {
    if let problem { return problem }
    if paused { return "Paused" }
    if !canPlay {
      if reservation != nil { return "Checking flight…" }
      return reading == nil ? "Waiting for game" : "Shot playback"
    }
    if saving > 0 && !armed { return "Saving video…" }
    if lowContrast { return "Low ball contrast · Try a different mat" }
    if candidateEligible != nil { return "Checking ball…" }
    if waitingForHeight { return "Checking camera height…" }
    if checkHeight { return "Check camera height" }
    if armed { return "Ready to swing" }
    return zone == nil ? "Place ball on the mark" : "Place one ball"
  }

  func start(
    _ setup: FullSwingClip, recorder: FullSwingRecorder, ballOnly: Pixel? = nil,
    zone: PortraitZone? = nil
  ) throws {
    guard !active else { return }
    if let profile = setup.foam {
      guard profile.isValid else { throw Issue("Check foam weight and diameter.") }
      guard mode == .practice || ClubLab.available else {
        throw Issue("Foam scoring needs the club model. Choose Capture only to record.")
      }
    }
    if setup.foam != nil, !PortraitAnalysis.available { throw Issue("Missing foam models.") }
    if mode != .practice, !(zone != nil && setup.club.isEmpty),
      let issue = PortraitClubSelection(setup.club, teeMM: setup.teeMM).problem(foam: setup.foam != nil)
    {
      throw Issue(issue)
    }
    // A zone may be empty. Solve geometry only after a real ball has been found.
    if mode != .practice && zone == nil { _ = try PortraitGeometry(setup) }
    let round: RoundRecord?
    if let map = gameMap {
      if let existing = session.round, existing.mapID == map.id {
        guard existing.camera == .swing else {
          throw Issue("Resume this session with the trail-side close-up.")
        }
        guard existing.portraitFoam == setup.foam else {
          throw Issue("Resume with the original ball profile or start a new session.")
        }
        round = existing
      } else {
        let choices = options ?? GameOptions()
        try choices.validate(for: map)
        var new = RoundRecord(map, options: choices, camera: .swing, golferID: session.golferID)
        new.portraitFoam = setup.foam
        round = new
      }
    } else {
      round = nil
    }
    let id = round?.id ?? UUID()
    let recordings = FullSwingClip.recent(for: session.golferID).filter { $0.automatic?.session == id }
    let prior = recordings.max { ($0.automatic?.sequence ?? 0) < ($1.automatic?.sequence ?? 0) }
    let key = UUID()
    let practice = mode == .practice
    let source = try PortraitMonitor(
      setup: setup, session: id, sequence: prior?.automatic?.sequence ?? 0, ballOnly: ballOnly,
      zone: zone, lensReference: zone == nil ? nil : recorder.lensReference
    ) {
      [weak self, weak recorder] event in
      DispatchQueue.main.async {
        if case .saved(let clip) = event, clip.alignment != nil, clip.automatic?.reviewOnly != true
        {
          // A completed take is always analyzed and archived, even after leaving the game.
          PortraitLibrary.shared.run(clip, practice: practice) {
            [weak self] result in
            guard let self, self.active, self.token == key else { return }
            self.analyzed(clip, result)
          }
        }
        guard let self, self.token == key, self.active else { return }
        self.receive(event)
        if case .stopped(let message) = event, let recorder {
          self.pause(recorder)
          recorder.markFailure(message)
        }
      }
    }
    if let round {
      if session.round?.id != round.id {
        try session.persist(round)
        if !session.rounds.contains(where: { $0.id == round.id }) {
          session.rounds.insert(round, at: 0)
        }
        session.open(round)
      }
    } else {
      session.round = nil
    }
    token = key
    recorder.club = setup.club
    recorder.teeMM = setup.teeMM ?? PortraitClubSelection(setup.club).teeMM
    recorder.useFoam = setup.foam != nil
    if let foam = setup.foam { recorder.profile = foam }
    count = 0
    keeping = false
    keepStatus = nil
    lastKept = nil
    lastReview = recordings.filter { $0.automatic?.reviewOnly == true && !$0.manuallyKept }.max {
      ($0.automatic?.sequence ?? 0) < ($1.automatic?.sequence ?? 0)
    }
    reads = 0
    latest = nil
    latestLabShot = nil
    last = nil
    reading = nil
    feedback = ""
    problem = nil
    inspecting = false
    reviewing = false
    needsFreshLock = false
    rendererFailed = false
    flightID = nil
    missedID = nil
    if mode == .shotLab, let round {
      let summary = SessionSummary(round, shots: session.currentShots, clips: recordings)
      count = summary.recordings.count
      reads = summary.accepted.count
      latestLabShot = summary.accepted.first
      latest = recordings.filter(SessionSummary.isAttempt).max {
        ($0.automatic?.sequence ?? 0) < ($1.automatic?.sequence ?? 0)
      }
      last = latest?.id ?? latestLabShot?.id
      if last != latestLabShot?.id { missedID = last }
    }
    captureFailure = nil
    self.zone = zone
    heightStatus = .assumed
    restingBall = nil
    monitor = source
    active = true
    #if targetEnvironment(simulator)
      if setup.capture.camera == "Synthetic preview" {
        Task {
          for _ in 0..<300 {
            guard active, token == key else { return }
            if canPlay { break }
            try? await Task.sleep(for: .milliseconds(100))
          }
          guard active, token == key, canPlay else { return }
          do { try await source.replay(setup) } catch { problem = error.localizedDescription }
        }
        return
      }
    #endif
    recorder.monitor(source)
  }

  @discardableResult
  func changeClub(_ club: String, recorder: FullSwingRecorder) -> Bool {
    changeSelection(recorder.selection(for: club), recorder: recorder)
  }

  func changeTee(_ height: Int, recorder: FullSwingRecorder) {
    changeSelection(PortraitClubSelection(recorder.club, teeMM: height), recorder: recorder)
  }

  @discardableResult
  private func changeSelection(_ next: PortraitClubSelection, recorder: FullSwingRecorder) -> Bool {
    guard canChangeClub, !recorder.busy, !recorder.markingLine,
      next.problem(foam: mode != .practice && recorder.useFoam) == nil else { return false }
    if recorder.selection == next { return true }
    guard monitor?.setClub(next) != false else { return false }
    let needsMarks = zone == nil && recorder.teeMM != next.teeMM
    if recorder.club == next.name {
      recorder.setTeeHeight(next.teeMM)
    } else {
      guard recorder.selectClub(next.name, practice: mode == .practice) else { return false }
    }
    recorder.rememberSetup()
    heightStatus = .assumed
    missedID = nil
    captureFailure = nil
    // A pending analysis still belongs in Clips, never under the next club.
    last = nil
    latest = nil
    reading = nil
    feedback = ""
    armed = false
    needsFreshLock = true
    lowContrast = false
    restingBall = nil
    if needsMarks {
      // The old measured aim depends on the original ball height. A pause
      // preserves this round and lets the player mark the new position.
      pause(recorder)
    }
    return true
  }

  func watch(_ callback: @escaping GameReply) {
    guard active, mode.rendersGame, reply == nil else {
      callback(nil, "Inactive or duplicate swing request.")
      return
    }
    reply = callback
    pending = true
  }

  func receive(_ event: PortraitMonitor.Event) {
    switch event {
    case .clearance(let status):
      heightStatus = status
    case .located(let point):
      restingBall = point
    case .armed, .searching, .lowContrast:
      candidateEligible = nil
      if case .armed = event, !paused {
        armed = true
        needsFreshLock = false
        captureFailure = nil
      } else {
        armed = false
        restingBall = nil
      }
      if case .lowContrast = event { lowContrast = true } else { lowContrast = false }
    case .checking:
      restingBall = nil
      if candidateEligible == nil { candidateEligible = canPlay }
      armed = false
    case .review(let id):
      // The ball was hidden. Save footage without replacing the last
      // attempt or consuming a watch, even while its analysis is pending.
      guard capturing[id] == nil else { return }
      candidateEligible = nil
      restingBall = nil
      armed = false
      capturing[id] = .review
      saving = capturing.count
    case .departure(let id):
      restingBall = nil
      guard capturing[id] == nil else { return }
      capturing[id] = .departure
      last = id
      captureFailure = nil
      missedID = nil
      armed = false
      saving = capturing.count
      reading = nil
      feedback = "Checking flight…"
      if mode != .practice && canPlay && !needsFreshLock && candidateEligible != false {
        reservation = id
      }
      candidateEligible = nil
    case .kept(let result):
      // This copy may finish during a real swing. Never consume its watch,
      // override the latest read or announce a failed detection.
      keeping = false
      switch result {
      case .success(let clip):
        count += 1
        lastKept = clip
        keepStatus = String(format: "Kept %.1f s in Clips · Video only", clip.clock?.seconds.last ?? 0)
      case .failure(let error):
        keepStatus = "Video copy failed · " + error.localizedDescription
      }
    case .saved(let clip):
      guard let kind = capturing.removeValue(forKey: clip.id) else { return }
      count += 1
      saving = capturing.count
      if kind == .review || clip.automatic?.reviewOnly == true {
        if reservation == clip.id { reservation = nil }
        if (clip.automatic?.sequence ?? 0) >= (lastReview?.automatic?.sequence ?? 0) {
          lastReview = clip
          keepStatus = "Video saved in Clips · No shot confirmed"
        }
        return
      }
      if clip.alignment == nil && reservation == clip.id { reservation = nil }
      if last == clip.id {
        latest = clip
        if clip.alignment == nil {
          missedID = clip.id
          feedback =
            clip.automatic?.zone == nil
            ? "Video saved · No target line for estimates"
            : "Video saved · Could not locate the ball on the ground"
        } else if mode == .shotLab && reservation != clip.id {
          missedID = clip.id
          feedback = "Video only"
        } else {
          feedback = "Video saved · Analyzing…"
        }
      }
    case .failed(let id, let error):
      let kind = capturing.removeValue(forKey: id)
      saving = capturing.count
      if kind == .review {
        keepStatus = "Review video could not be saved · " + error
        return
      }
      if reservation == id { reservation = nil }
      if last == id {
        captureFailure = error
        feedback = "Capture error · " + error
      }
    case .stopped(let error): problem = error
    }
  }

  func analyzed(_ clip: FullSwingClip, _ outcome: Result<PortraitAnalysis, Error>) {
    guard clip.automatic?.reviewOnly != true else { return }
    let eligible = reservation == clip.id
    // Late captures and swings during review stay in Clips only.
    if mode == .shotLab && !eligible { return }
    if eligible { reservation = nil }
    do {
      let result = try outcome.get()
      guard result.clipID == clip.id, !result.manual,
        result.matches(clip),
        (clip.foam != nil) == (result.foam != nil)
      else { throw Issue("No matching automatic reading.") }
      if let native = result.live3D, native.launch == nil {
        throw Issue(native.issue ?? "3D launch uncertain. No score.")
      }
      if result.timingUncertain == true {
        if last == clip.id {
          missedID = clip.id
          feedback = result.ballSizeMismatch(clip)
            ? "Unexpected ball size · Check lens and tee heights · No score"
            : "Ball tracked · Timing uncertain · No score"
        }
        return
      }
      if !result.permitsStrike(for: clip) {
        if last == clip.id {
          missedID = clip.id
          feedback = (result.strike?.summary ?? "Strike unconfirmed") + " · No score"
        }
        return
      }
      if result.launchOnly {
        guard result.values.count == 3, result.values[0] > 0, !result.track.isEmpty else {
          throw Issue("No usable ball track.")
        }
        if last == clip.id {
          missedID = clip.id
          if let rpm = result.reviewSpin(clip) {
            feedback = String(format: "%.1f mph · Est. %.0f rpm · No score", result.values[0], rpm)
          } else {
            feedback = String(format: "Ball tracked at %.1f mph · No score · Video saved", result.values[0])
          }
        }
        return
      }
      guard let flight = result.projection else {
        if let foam = result.foam, let launch = foam.launch, launch.mph.isFinite, launch.mph > 0 {
          if last == clip.id {
            missedID = clip.id
            feedback = String(format: "Foam tracked at %.1f mph · %@ · Video saved", launch.mph, foam.status)
          }
          // Leave carry blank and the game watch open for the next shot.
          return
        }
        throw Issue(result.live3D?.estimatedSpin.reason ?? result.foam?.status ?? "No usable trajectory.")
      }
      var payload: [String: Any]?
      if mode == .shotLab {
        latestLabShot = try Self.saveReading(clip, result, in: session).shot
      } else if eligible {
        guard reply != nil else { throw Issue("No pending swing request.") }
        payload = try Self.saveShot(clip, result, in: session)
      }
      reads += 1
      if last == clip.id {
        let displayed = (mode == .practice ? result.rtxPracticeFlight
          : session.saved.first { $0.id == clip.id }?.rangeFlight) ?? flight
        reading = Reading(id: clip.id, speed: displayed.launch.mph, carry: displayed.carryYards,
          side: displayed.sideYards)
        feedback = mode != .practice && !eligible ? "Video only" : ""
      }
      guard let payload, let callback = reply else { return }
      flightID = clip.id
      reply = nil
      pending = false
      callback(payload, nil)
    } catch let error as ShotSaveFailure {
      // The camera already saved the video. Do not announce a missed detection.
      if last == clip.id {
        captureFailure = error.reason
        feedback = error.localizedDescription
      }
    } catch {
      if last == clip.id {
        missedID = clip.id
        feedback = "Video saved · " + error.localizedDescription
      }
      // Leave the same watch pending for a legitimate next ball.
    }
  }

  static func saveShot(_ clip: FullSwingClip, _ result: PortraitAnalysis, in session: Session)
    throws -> [String: Any]
  {
    let coefficients = clip.foam == nil && result.live3D == nil
      ? try PortraitAnalysis.flightCoefficients() : RegulationFlight.flightProfile
    let launch = try saveReading(clip, result, in: session).launch
    return [
      "id": clip.id.uuidString, "club": clip.club, "speed": launch.speed,
      "loft": launch.loft, "direction": launch.direction, "spin": launch.spin,
      "axis": launch.axis, "aero": coefficients,
    ]
  }

  /// Persist the same validated launch for both the dashboard and playable courses.
  private static func saveReading(_ clip: FullSwingClip, _ result: PortraitAnalysis, in session: Session)
    throws -> (shot: Shot, launch: GameLaunch)
  {
    guard let round = session.round, round.camera == .swing, round.ended == nil,
      clip.golferID == session.golferID, clip.automatic?.session == round.id, clip.automatic?.reviewOnly != true,
      clip.id == result.clipID, !result.manual, !result.launchOnly,
      (result.live3D != nil || PortraitGeometry.clubKey(clip.club) != nil),
      result.matches(clip), clip.viewpoint == .trailArm,
      round.portraitFoam == clip.foam, (result.foam != nil) == (clip.foam != nil),
      !clip.mountChanged, !clip.interrupted, clip.clock != nil,
      !session.saved.contains(where: { $0.id == clip.id }), result.projection != nil,
      result.permitsStrike(for: clip),
      (result.live3D?.launch != nil || !result.track.isEmpty)
    else { throw Issue("This swing cannot be scored in the current round.") }
    let calibration: Calibration
    if clip.foam != nil {
      guard let foam = result.foam, foam.projectionClub == clip.club, result.flight == nil,
        let observed = foam.launch, let delivery = foam.clubDelivery,
        let simulated = ClubImpact.launch(
          club: clip.club, delivery: delivery, elevation: observed.elevation,
          direction: observed.direction),
        simulated == foam.regulationProjection?.launch
      else {
        throw Issue("Foam reading does not match the selected club.")
      }
      calibration = try PortraitGeometry(clip).foamSetup(clip, refinedBall: result.refinedFoamBall)
    } else {
      var config = Calibration.initial
      config.tee = Double(clip.teeMM ?? 0) / 1000
      if let native = result.live3D, let space = native.space, let alignment = clip.alignment {
        config.height = space.height
        config.up = space.up
        config.focal = space.fx
        config.ball = space.project(space.rest) ?? alignment.ballRaw
        config.matStart = clip.automatic?.zone?.targetLine?.nearRaw
        config.target = clip.automatic?.zone?.targetLine?.farRaw ?? alignment.targetRaw
        config.readout = native.readout
      } else if let mount = clip.capture.stereo, let height = mount.heightMeters,
        let up = mount.groundUp, let focal = mount.focalPixels, let alignment = clip.alignment {
        config.height = height
        config.up = up
        config.focal = focal / 2
        config.ball = alignment.ballRaw
        config.target = alignment.targetRaw
        config.readout = clip.configuredReadoutSeconds ?? 0
      }
      calibration = config
    }
    var shot = Shot(
      id: clip.id, date: clip.automatic?.detectedAt ?? clip.requestedAt,
      calibration: calibration, capture: clip.capture, reference: Reference(club: clip.club),
      analysis: result.foam, rangeFlight: result.flight, portraitClipID: clip.id, golferID: clip.golferID)
    if let native = result.live3D, let flight = result.flight, let clock = clip.clock {
      let spin = SpinReading(source: .estimated, rpm: flight.launch.rpm, axisDegrees: flight.launch.axis,
        reason: "Spin estimated from the 3D launch.")
      shot.analysis = native.analysis(times: clock.seconds, spin: spin)
    }
    guard let saved = shot.loadPortraitClip(), saved.automatic?.session == round.id,
      saved.foam == clip.foam, saved.club == clip.club, let launch = shot.launchForPlay,
      launch.valid
    else {
      throw Issue("Incomplete portrait reading.")
    }
    if result.live3D == nil {
      shot.freezePortraitImpact(result, clip: clip)
      if result.rtxDetector == true { shot.applyRTX(result.rtx) }
    }
    try session.link(&shot)
    do {
      try shot.save()
    } catch {
      throw ShotSaveFailure(reason: error.localizedDescription)
    }
    session.replace(shot)
    return (shot, shot.launchForPlay ?? launch)
  }

  func pause(_ recorder: FullSwingRecorder, finish: Bool = false) {
    guard active else { return }
    active = false
    token = UUID()
    monitor = nil
    heightStatus = .assumed
    restingBall = nil
    recorder.monitor(nil)
    countdown.finish(play: false)
    let cancel = reply
    reply = nil
    pending = false
    reservation = nil
    cancel?(NSNull(), nil)
    capturing.removeAll()
    saving = 0
    keeping = false
    lowContrast = false
    inspecting = false
    reviewing = false
    flightID = nil
    candidateEligible = nil
    armed = false
    committing = false
    if finish { session.closeGame(finish: true) }
  }
}
