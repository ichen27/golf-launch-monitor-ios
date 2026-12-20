import SwiftUI

enum PortraitMode: String, CaseIterable {
  case practice = "Capture only"
  case range = "Range"
  case closest = "Closest to the Pin"
  case course = "Play a Course"
  var map: GameMap? {
    switch self {
    case .practice: return nil
    case .range: return .range
    case .closest: return .closest
    case .course: return GameMap.courses.first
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
  @Published private(set) var active = false
  @Published private(set) var armed = false
  @Published private(set) var pending = false
  @Published private(set) var saving = 0
  @Published private(set) var count = 0
  @Published private(set) var reads = 0
  @Published private(set) var feedback = ""
  @Published private(set) var latest: FullSwingClip?
  @Published private(set) var problem: String?
  @Published var committing = false
  @Published private(set) var reservation: UUID?

  private var reply: GameReply?
  private var token = UUID()
  private var monitor: PortraitMonitor?
  private var capturing = Set<UUID>()
  private var last: UUID?

  init(resume: RoundRecord? = nil, golferID: UUID? = nil) {
    session = Session(golferID: golferID)
    session.demo = false
    if let resume, resume.portrait == true, resume.ended == nil,
      let choice = PortraitMode.allCases.first(where: { $0.map?.id == resume.mapID })
    {
      mode = choice
      session.open(resume)
    }
  }

  var canPlay: Bool { mode == .practice || (pending && reservation == nil && !committing) }
  var finishingSwing: Bool { committing || reservation != nil || saving > 0 }
  var message: String {
    if let problem { return problem }
    if !canPlay {
      if reservation != nil { return "Checking flight…" }
      return "Wait for the next turn · Camera running"
    }
    if saving > 0 && !armed { return "Swing detected · Saving…" }
    if armed { return "Ready to swing" }
    return zone == nil ? "Place ball on the mark" : "Place a ball in the zone"
  }

  func start(
    _ setup: FullSwingClip, recorder: FullSwingRecorder, ballOnly: Pixel? = nil,
    zone: PortraitZone? = nil
  ) throws {
    guard !active else { return }
    guard PortraitAnalysis.available else { throw Issue("Missing portrait models.") }
    if mode != .practice,
      let issue = PortraitClubSelection(setup.club, teeMM: setup.teeMM).problem
    {
      throw Issue(issue)
    }
    // A zone may be empty. Solve geometry only after a real ball has been found.
    if mode != .practice && zone == nil { _ = try PortraitGeometry(setup) }
    let round: RoundRecord?
    if let map = mode.map {
      if let existing = session.round, existing.mapID == map.id {
        round = existing
      } else {
        var new = RoundRecord(map, golferID: session.golferID)
        new.portrait = true
        round = new
      }
    } else {
      round = nil
    }
    let id = round?.id ?? UUID()
    let prior =
      FullSwingClip.recent(for: session.golferID).compactMap { clip -> Int? in
        guard clip.automatic?.session == id else { return nil }
        return clip.automatic?.sequence
      }.max() ?? 0
    let key = UUID()
    let source = try PortraitMonitor(
      setup: setup, session: id, sequence: prior, ballOnly: ballOnly, zone: zone
    ) {
      [weak self, weak recorder] event in
      DispatchQueue.main.async {
        if case .saved(let clip) = event, clip.alignment != nil {
          // A completed take is always analyzed and archived, even after leaving the game.
          PortraitLibrary.shared.run(clip) { [weak self] result in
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
    count = 0
    reads = 0
    latest = nil
    last = nil
    feedback = ""
    problem = nil
    self.zone = zone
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

  func changeClub(_ club: String, recorder: FullSwingRecorder) {
    let next = PortraitClubSelection(club)
    guard active, !finishingSwing, next.problem == nil, recorder.selection != next else { return }
    let needsMarks = zone == nil && recorder.teeMM != next.teeMM
    recorder.selectClub(club)
    // A pending analysis still belongs in Clips, never under the next club.
    last = nil
    latest = nil
    feedback = ""
    armed = false
    if needsMarks {
      // The old measured aim depends on the original ball height. A pause
      // preserves this round and lets the player mark the new position.
      pause(recorder)
    } else {
      monitor?.setClub(next)
    }
  }

  func watch(_ callback: @escaping GameReply) {
    guard active, mode != .practice, reply == nil else {
      callback(nil, "Inactive or duplicate swing request.")
      return
    }
    reply = callback
    pending = true
  }

  func receive(_ event: PortraitMonitor.Event) {
    switch event {
    case .armed: armed = true
    case .searching: armed = false
    case .departure(let id):
      guard capturing.insert(id).inserted else { return }
      last = id
      armed = false
      saving = capturing.count
      feedback = "Swing detected"
      if mode != .practice && canPlay { reservation = id }
    case .saved(let clip):
      guard capturing.remove(clip.id) != nil else { return }
      count += 1
      saving = capturing.count
      if clip.alignment == nil && reservation == clip.id { reservation = nil }
      if last == clip.id {
        latest = clip
        if clip.alignment == nil {
          feedback =
            clip.automatic?.zone == nil
            ? "Video saved · No target line for estimates"
            : "Video saved · Could not locate the ball on the ground"
        } else {
          feedback = "Video saved · Analyzing…"
        }
      }
    case .failed(let id, let error):
      capturing.remove(id)
      saving = capturing.count
      if reservation == id { reservation = nil }
      feedback = "Capture error · " + error
    case .stopped(let error): problem = error
    }
  }

  func analyzed(_ clip: FullSwingClip, _ outcome: Result<PortraitAnalysis, Error>) {
    let eligible = reservation == clip.id
    if eligible { reservation = nil }
    do {
      let result = try outcome.get()
      guard result.clipID == clip.id, !result.manual, let flight = result.flight else {
        throw Issue("No usable trajectory.")
      }
      reads += 1
      if last == clip.id {
        feedback = String(format: "%.1f mph · %.1f yd", result.values[0], flight.carryYards)
        if mode != .practice && !eligible { feedback += " · Video only" }
      }
      guard eligible, let callback = reply else { return }
      let payload = try Self.saveShot(clip, result, in: session)
      reply = nil
      pending = false
      callback(payload, nil)
    } catch {
      if last == clip.id { feedback = "No score · Video saved · " + error.localizedDescription }
      // Leave the same watch pending for a legitimate next ball.
    }
  }

  static func saveShot(_ clip: FullSwingClip, _ result: PortraitAnalysis, in session: Session)
    throws -> [String: Any]
  {
    guard let round = session.round, round.portrait == true, round.ended == nil,
      clip.golferID == session.golferID, clip.automatic?.session == round.id, clip.id == result.clipID, !result.manual,
      result.model == PortraitAnalysis.version, clip.viewpoint == .trailArm,
      !clip.mountChanged, !clip.interrupted, clip.clock != nil,
      !session.saved.contains(where: { $0.id == clip.id }), let flight = result.flight,
      !result.track.isEmpty
    else { throw Issue("This swing cannot be scored in the current round.") }
    let coefficients = try PortraitAnalysis.flightCoefficients()
    var shot = Shot(
      id: clip.id, date: clip.automatic?.detectedAt ?? clip.requestedAt,
      calibration: .initial, capture: clip.capture, reference: Reference(club: clip.club),
      rangeFlight: flight, portraitClipID: clip.id, golferID: clip.golferID)
    guard shot.loadPortraitClip()?.automatic?.session == round.id, let launch = shot.launchForPlay,
      launch.valid
    else {
      throw Issue("Incomplete portrait reading.")
    }
    try session.link(&shot)
    try shot.save()
    session.replace(shot)
    return [
      "id": clip.id.uuidString, "club": clip.club, "speed": launch.speed,
      "loft": launch.loft, "direction": launch.direction, "spin": launch.spin,
      "axis": launch.axis, "aero": coefficients,
    ]
  }

  func pause(_ recorder: FullSwingRecorder, finish: Bool = false) {
    guard active else { return }
    active = false
    token = UUID()
    monitor = nil
    recorder.monitor(nil)
    countdown.finish(play: false)
    let cancel = reply
    reply = nil
    pending = false
    reservation = nil
    cancel?(NSNull(), nil)
    capturing.removeAll()
    saving = 0
    armed = false
    committing = false
    if finish { session.closeGame(finish: true) }
  }
}
