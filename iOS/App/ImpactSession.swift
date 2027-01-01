import Foundation

extension StrikeCapture {
  var sensorUp: V3 {
    let bank = roll * .pi / 180
    let pitch = tilt * .pi / 180
    return V3(sin(bank) * cos(pitch), cos(bank) * cos(pitch), -sin(pitch))
  }
}

extension RoundRecord {
  func impactPilot(lastClub: String?) -> ImpactPilot? {
    switch camera {
    case .lead: return .strike
    case .closeTrail:
      let captured = lastClub.flatMap { ["Driver", "7 iron"].contains($0) ? $0 : nil }
      return (captured ?? impactClub) == "Driver" ? .closeDriver : .closeIron
    case .horizontal, .swing: return nil
    }
  }
}

extension StrikeAttempt {
  /// The original luma frames live in Saved impacts. A shot stores the launch
  /// and club estimates actually used, never a recomputation on a later model.
  func sessionShot(in round: RoundRecord) throws -> Shot {
    let camera: GameCamera = burst.close ? .closeTrail : .lead
    let clubName = burst.close ? (burst.closeDriver ? "Driver" : "7 iron") : (burst.club ?? "")
    guard round.camera == camera, round.ended == nil, burst.sessionID == round.id,
      burst.foam == nil, ClubBag.valid(clubName),
      !burst.close || burst.club == nil || burst.club == clubName,
      Calibration.teeRangeMM.contains(burst.placement?.teeMM ?? 0),
      burst.width == 960, burst.height == 540, !burst.frames.isEmpty,
      (30...(burst.isUltraWideLead ? 120.0 : 110.0)).contains(burst.fov),
      !burst.isUltraWideLead || burst.leadOptics?.validForUltraWide == true,
      burst.roll.isFinite, burst.tilt.isFinite
    else { throw Issue("Impact capture does not match this session.") }

    let times = burst.frames.map(\.time)
    let intervals = zip(times, times.dropFirst()).map { $1 - $0 }.sorted()
    guard times.allSatisfy(\.isFinite), intervals.allSatisfy({ $0 > 0 }) else {
      throw Issue("Invalid impact frame times.")
    }
    let period = intervals.isEmpty ? 0 : intervals[intervals.count / 2]
    let fps = period >= 0.001 ? Int((1 / period).rounded()) : 0
    let main = burst.hasNativeLead
    var capture = CaptureInfo(
      fps: fps, width: main ? 1920 : burst.width, height: main ? 1080 : burst.height,
      exposure: burst.frames[burst.departure].exposure, iso: burst.frames[burst.departure].iso,
      camera: burst.leadOptics?.label ?? camera.label, demo: false,
      groundScan: MatScanSnapshot.validatedFeatures(
        burst.groundScan, position: burst.close ? .trail : .lead, up: burst.sensorUp))
    capture.stereo = burst.stereo
    capture.leadOptics = burst.leadOptics
    if burst.placement?.cameraRelative == true { capture.cameraRelative = true }
    capture.exposureOffset = burst.frames[burst.departure].exposureOffset
    var config = Calibration.initial
    config.up = burst.sensorUp
    config.focal = burst.stereo?.focalPixels.map { $0 * Double(burst.width) / 1920 }
      ?? Double(burst.width) / (2 * tan(burst.fov * .pi / 360))
    if burst.isUltraWideLead || (main && burst.stereo?.heightMeters == nil),
      let k = burst.leadOptics { config.focal = k.fx }
    config.height = burst.stereo?.heightMeters
      ?? Double(burst.placement?.lensCM ?? (burst.close ? 120 : 160)) / 100
    config.tee = Double(burst.placement?.teeMM ?? 0) / 1000
    config.readout = burst.assumedReadoutSeconds
    config.matStart = burst.placement?.first
    if let end = burst.placement?.second { config.target = end }
    if let ball = burst.samples.first { config.ball = Pixel(ball.x, ball.y) }

    // Keep the raw positions, exposure data and geometry in capture.json. The
    // landscape movie track would require a different detector and clock.
    let status: String
    if launch == nil { status = "No read · impact saved" }
    else if flight == nil { status = "Launch saved · flight unavailable" }
    else { status = spin.source == .optical ? "Optical spin" : "Estimated spin" }
    var analysis = Analysis(times: times, track: [], launch: launch, status: status, spin: spin)
    if let native = burst.live3D { analysis = native.analysis(times: times, spin: spin) }
    else { analysis.detectorName = camera.label }
    analysis.horizontalDelivery = horizontalDelivery
    if spin.source == .optical, calculated.source == .estimated { analysis.priorSpin = calculated }
    var shot = Shot(id: burst.id, date: burst.recordedAt, calibration: config, capture: capture,
      reference: Reference(club: clubName), analysis: analysis)
    shot.golferID = round.golferID
    shot.rangeFlight = flight
    shot.impactCamera = camera
    shot.impactClub = clubName
    // A missing Ultra Wide model is an unscored recording. A legacy Main
    // fit cannot supply launch or turn a 0.5× no-read into a score.
    if burst.live3D != nil || burst.isUltraWideLead { return shot }
    let motion = burst.close
      ? TrailFit.current.map { burst.closeDriver ? $0.driver.use : $0.iron.use } : nil
    shot.sharedImpact = SharedImpactCapture.horizontal(shot, closeMotion: motion, attempt: self)
    if camera == .lead {
      shot.applySharedFlight()
      shot.applyRTX(rtx)
    }
    return shot
  }
}

extension Session {
  /// Setup and foam rehearsals never create an empty game. Re-alignment after a
  /// stroke must use the current checkpoint rather than the original view value.
  @MainActor func startImpact(
    _ pilot: ImpactPilot, map: GameMap, options: GameOptions?, resume: RoundRecord?
  ) throws -> RoundRecord {
    let camera: GameCamera = pilot == .strike ? .lead : .closeTrail
    guard !busy, round == nil || round?.id == resume?.id else {
      throw Issue("Finish the current shot before changing cameras.")
    }
    let record: RoundRecord
    if let resume {
      guard let existing = rounds.first(where: { $0.id == resume.id }),
        existing.camera == camera, existing.mapID == map.id, existing.ended == nil
      else { throw Issue("Open this session with its original camera and game.") }
      try existing.options?.validate(for: map)
      record = existing
    } else {
      let settings = options ?? GameOptions()
      try settings.validate(for: map)
      var item = RoundRecord(map, options: settings, camera: camera, golferID: golferID)
      item.impactClub = pilot == .strike
        ? ClubBag.current(for: golferID) : (pilot == .closeDriver ? "Driver" : "7 iron")
      try item.save()
      rounds.insert(item, at: 0)
      record = item
    }
    round = record
    // Save one of the three positions. The closer mount has a separate
    // club-specific setup, selected explicitly for each new game.
    PhonePosition(camera).camera.remember()
    return record
  }

  @MainActor func saveImpact(_ attempt: StrikeAttempt, in requested: RoundRecord) throws -> Shot {
    guard let active = round, requested.id == active.id, active.ended == nil,
      active.camera.usesBurst, attempt.burst.sessionID == active.id
    else { throw Issue("This impact session is no longer active.") }
    if let previous = saved.first(where: { $0.id == attempt.burst.id }) {
      guard previous.roundID == active.id, previous.impactCamera == active.camera else {
        throw Issue("This impact was saved in a different session.")
      }
      return previous
    }
    var shot = try attempt.sessionShot(in: active)
    try link(&shot)
    try shot.save()
    replace(shot)
    return shot
  }

  @MainActor func exitImpact(finish: Bool) throws {
    guard var item = round, item.camera.usesBurst else { return }
    if finish && item.ended == nil {
      if let id = item.checkpoint?.pending {
        guard let stroke = currentShots.first(where: { $0.id == id })?.game else {
          throw Issue("Reopen the round to resolve the pending shot.")
        }
        item.checkpoint?.finish(with: stroke)
      }
      item.ended = Date()
      try persist(item)
    }
    round = nil
  }
}
