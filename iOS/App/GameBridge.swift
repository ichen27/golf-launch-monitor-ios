import Foundation

struct GameEvent: Decodable {
  enum Action: String, Decodable { case checkpoint, shot, mulligan, record, complete }
  let action: Action
  let state: GameCheckpoint
  let shot: GameStroke?
}

extension Shot {
  // Course and Range use different fallbacks for an empty club. Send the same
  // literal to both so that a missing selection cannot accept an arbitrary club.
  var impactGameClub: String {
    let name = impactClub ?? reference.club
    return name.isEmpty ? "Recorded swing" : name
  }
}

extension Session {
  // Keep the old shot readable until the round accepts the new stroke.
  // A failed final compaction is harmless. Store.list resolves the receipt.
  @MainActor func commitGame(
    _ stroke: GameStroke, for shot: Shot, in room: RoundRecord,
    checkpoint: (RoundRecord) throws -> Void
  ) throws -> Shot {
    guard room.id == shot.roundID, stroke.id == shot.id else { throw Issue("Wrong shot or session.") }
    var item = room
    var staged = shot
    let receipt = UUID()
    staged.stagedGame = .init(receipt: receipt, stroke: stroke)
    try staged.save()
    var receipts = item.gameReceipts ?? [:]
    receipts[shot.id.uuidString] = receipt
    item.gameReceipts = receipts
    try checkpoint(item)
    staged.resolveGame(in: item)
    try? staged.save()
    replace(staged)
    return staged
  }

  // A renderer cannot choose a session or attach an arbitrary file.
  @MainActor func accept(_ event: GameEvent, in roundID: UUID) async throws {
    guard var item = round, item.id == roundID, item.ended == nil, let map = item.map else {
      throw Issue("This session is no longer active.")
    }
    try event.state.validate(for: map)
    if map.mode == .course {
      guard item.holeNumbers.contains(event.state.number),
        (event.state.altitude ?? 0) == Double(item.options?.altitudeMeters ?? 0)
      else { throw Issue("The game changed this round’s holes or altitude.") }
    }
    let previous = item.checkpoint?.pending
    switch event.action {
    case .shot:
      guard let stroke = event.shot,
        map.mode != .course ? event.state.pending == nil : stroke.id == event.state.pending,
        stroke.target == event.state.target, stroke.hole == event.state.number,
        stroke.stroke == event.state.strokes + 1,
        previous == nil || previous == stroke.id
      else { throw Issue("Unexpected shot order.") }
      try stroke.validate(for: map)
      guard stroke.aim == event.state.aim, stroke.aimDistance == event.state.aimDistance,
        stroke.altitude == event.state.altitude, stroke.wind == event.state.wind,
        stroke.bearing == event.state.bearing
      else { throw Issue("Shot conditions do not match this turn.") }
      if item.camera.usesBurst {
        guard stroke.source == .capture, let original = currentShots.first(where: { $0.id == stroke.id }),
          original.impactCamera == item.camera,
          original.impactGameClub == stroke.club
        else { throw Issue("This stroke does not match the impact camera or club.") }
      }
      var shot: Shot
      if let existing = saved.first(where: { $0.id == stroke.id }) {
        guard existing.roundID == roundID, existing.hole == stroke.hole || map.mode != .course,
          (existing.game == nil && stroke.source == .capture
            && existing.launchForPlay?.valid == true)
            || (existing.game?.id == stroke.id
              && (previous == stroke.id || map.mode != .course))
        else { throw Issue("Shot does not belong to this session.") }
        if existing.game != nil { return }
        guard existing.launchForPlay == stroke.launch else {
          throw Issue("The map changed the measured launch.")
        }
        shot = existing
      } else {
        guard stroke.source != .capture else { throw Issue("Capture is missing.") }
        shot = Shot(
          id: stroke.id, calibration: .initial, capture: FlightMovie.format, reference: Reference())
        try link(&shot)
        shot.reference.club = stroke.club
        shot.hole = map.mode == .course ? stroke.hole : nil
      }
      if let preview = item.previewSession,
        preview != (stroke.source != .capture || shot.capture.demo) {
        throw Issue("Keep examples and recorded swings in separate sessions.")
      }
      shot.mapID = item.mapID
      item.checkpoint = event.state
      shot = try commitGame(stroke, for: shot, in: item, checkpoint: persist)
      if shot.virtual && !shot.hasMovie {
        do {
          try await FlightMovie.write(stroke, to: shot.movie)
          shot.error = nil
        } catch { shot.error = "Replay unavailable · " + error.localizedDescription }
        try shot.save()
        replace(shot)
        if let message = shot.error { notice = message }
      }
      return
    case .complete:
      // Only the accepted final approach can end an itinerary. A replay or
      // viewing the scorecard must never advance the game.
      guard map.mode == .course, var last = item.checkpoint,
        let id = previous, let stroke = currentShots.first(where: { $0.id == id })?.game,
        event.state.pending == nil, event.state.number == last.number
      else { throw Issue("No final stroke to accept.") }
      last.finish(with: stroke)
      guard last.pending == nil, last.scores == event.state.scores,
        item.holeNumbers.allSatisfy({ last.scores[$0 - 1] != nil })
      else { throw Issue("The selected holes are not complete.") }
      item.checkpoint = last
      item.ended = Date()
      try persist(item)
      return
    case .mulligan:
      guard item.options?.mulligans != false else { throw Issue("Mulligans are off.") }
      guard let id = previous, event.state.pending == nil,
        let shot = currentShots.first(where: { $0.id == id }), var stroke = shot.game
      else {
        throw Issue("No pending stroke.")
      }
      stroke.mulligan = true
      item.checkpoint = event.state
      _ = try commitGame(stroke, for: shot, in: item, checkpoint: persist)
      return
    case .record, .checkpoint:
      guard event.state.pending == nil else { throw Issue("Invalid checkpoint.") }
    }
    item.checkpoint = event.state
    try persist(item)
  }

  func initialGameOptions(_ item: RoundRecord) throws -> String {
    guard let options = item.options, let map = item.map else { return "null" }
    try options.validate(for: map)
    struct Settings: Encodable {
      let holes: [Int]
      let mulligans: Bool
      let windMPH, windDegrees, altitudeMeters, targetYards: Int
    }
    let settings = Settings(
      holes: options.holes.numbers, mulligans: options.mulligans, windMPH: options.windMPH,
      windDegrees: options.windDegrees, altitudeMeters: options.altitudeMeters,
      targetYards: options.targetYards)
    return String(decoding: try JSONEncoder().encode(settings), as: UTF8.self)
  }

  func initialGameData(_ item: RoundRecord) throws -> String {
    guard let checkpoint = item.checkpoint else { return "null" }
    struct Mark: Encodable {
      let club: String
      let hole: Int
      let end: [Double]
      let miss, carry: Double
      let target: Double?
      let hit: Bool?
    }
    struct Resume: Encodable {
      let state: GameCheckpoint
      let shot: GameStroke?
      let marks: [Mark]
    }
    // Keep the original game coordinates. Pin games score the first bounce.
    // The pending stroke is drawn by playback until accepted or discarded.
    let history = shots(in: item.id)
    let marks = history.reversed().compactMap { shot -> Mark? in
      guard let game = shot.game, game.mulligan != true, shot.id != checkpoint.pending,
        game.first.count == 2, game.end.count == 2
      else { return nil }
      return Mark(
        club: game.club, hole: game.hole, end: item.mode == .closest ? game.first : game.end,
        miss: game.remaining / 0.9144, carry: game.carry / 0.9144, target: game.target,
        hit: game.onGreen)
    }
    let pending = history.first(where: { $0.id == checkpoint.pending })?.game
    if checkpoint.pending != nil && pending == nil { throw Issue("Saved shot missing.") }
    return String(
      decoding: try JSONEncoder().encode(Resume(state: checkpoint, shot: pending, marks: marks)),
      as: UTF8.self)
  }
}
