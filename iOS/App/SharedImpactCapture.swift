import Foundation

/// Freeze the comparison when the original result is saved. Do not reconstruct
/// evidence from an editable club, a replay, or a simulated regulation launch.
enum SharedImpactCapture {
  private typealias Field = SharedImpact.Field
  private typealias Source = SharedImpact.Source
  private typealias Reading = SharedImpact.Reading

  // Multipliers describe support in this recording, not calibrated accuracy.
  // Omit missing evidence. Normalize residuals by the corresponding tracker's
  // acceptance limit, without treating raw pixel errors as mph or degrees.
  private static func fit(_ relativeError: Double) -> Double {
    1 / (1 + relativeError * relativeError)
  }

  private static func support(_ frames: [Double]) -> Double? {
    guard frames.count > 1, let start = frames.first, let end = frames.last,
      zip(frames, frames.dropFirst()).allSatisfy({ $0.isFinite && $1.isFinite && $0 < $1 })
    else { return nil }
    // Independent displacements per possible frame. Gaps and short arcs
    // reduce support. Round out the sub-frame rolling shutter adjustment.
    let count = Double(frames.count)
    return (count - 1) / max(count, 1 + (end - start).rounded())
  }

  private static func ball(
    frames: [Double], scores: [Double], residual: Double?, errors: SIMD3<Double>?
  ) -> [Field: Double] {
    let valid = scores.filter { (0...1).contains($0) }
    let presence = valid.isEmpty ? 1 : valid.reduce(0, +) / Double(valid.count)
    let common = presence * (support(frames) ?? 1) * (residual.map(fit) ?? 1)
    guard common.isFinite, !valid.isEmpty || residual != nil || !frames.isEmpty else { return [:] }
    let e = errors ?? .zero
    return [.mph: common * fit(e.x), .elevation: common * fit(e.y),
      .direction: common * fit(e.z)]
  }

  // A horizontal center error affects direction, vertical affects elevation.
  // Diameter contributes depth information. The centers-only solver ignores it.
  private static func precision(_ pixels: SIMD3<Double>?, centersOnly: Bool) -> SIMD3<Double>? {
    guard let p = pixels else { return nil }
    return SIMD3(centersOnly ? hypot(p.x, p.y) : p.z, p.y, p.x)
  }

  private static func trail(_ analysis: Analysis, launch: Launch, fps: Double) -> [Field: Double] {
    let track = analysis.track
    let errors = track.compactMap(\.pixelErrors)
    let mean = errors.isEmpty ? nil : errors.reduce(SIMD3<Double>.zero, +) / Double(errors.count)
    var q = ball(frames: track.map { $0.time * fps }, scores: track.map(\.probability),
      residual: launch.medianPixelError / 2.5,
      errors: precision(mean, centersOnly: analysis.driverRecovery == true))
    if let count = analysis.clubDelivery?.count, count > 1 {
      // DeliveryNet's per-axis errorScale remains the primary signal.
      for key in [Field.speed, .path, .attack] { q[key] = Double(count - 1) / Double(count) }
    }
    if let mm = analysis.contactDisagreementMM {
      q[.lateralMM] = fit(mm.x / 8)
      q[.heightMM] = fit(mm.y / 6)
    }
    return q
  }

  private static func burst(
    _ attempt: StrikeAttempt, launch: Launch, fps: Double
  ) -> [Field: Double] {
    let airborne = attempt.burst.samples.dropFirst()
    var q = ball(frames: airborne.map { $0.time * fps }, scores: [],
      residual: launch.medianPixelError / 3, errors: attempt.ballFitErrors)
    if let head = attempt.club {
      q.merge(clubQuality(head, close: attempt.closeTrack, fps: fps)) { _, value in value }
    }
    return q
  }

  static func clubQuality(
    _ head: StrikeClub, close: TrailImpact?, fps: Double
  ) -> [SharedImpact.Field: Double] {
    var q = [Field: Double]()
    // Replay points can exist when the fit failed. Only the accepted club
    // track and its own silhouette diagnostics can support delivery.
    let visible = support(head.points.map { $0.time * fps }) ?? 1
    if let edge = head.edgeFit, !head.points.isEmpty {
      let motion = visible * (head.imageConfidence ?? 1)
      q[.speed] = motion * fit(edge.alongRMS / 0.006)
      q[.path] = motion * fit(edge.crossRMS / 0.006)
      let normal = motion * Double(edge.normals) / Double(head.points.count)
      q[.face] = normal * fit(edge.angleRMS / 0.045)
      q[.lateralMM] = normal * fit(edge.crossRMS / 0.004)
    } else if let x = close?.values, x.count == 28 {
      // TrailImpact regresses each side separately. Compare intercepts at
      // contact relative to the observed silhouette's span and thickness.
      // Impact changes velocity, so never compare before/after speeds.
      let span = abs(x[16]) + abs(x[26]), width = abs(x[17]) + abs(x[27])
      guard span > 0, width > 0 else { return q }
      q[.speed] = visible * fit(2 * (x[8] - x[18]) / width)
      q[.path] = visible * fit(2 * (x[10] - x[20]) / span)
      q[.face] = visible * fit(atan(x[14]) - atan(x[24]))
      q[.lateralMM] = visible * fit(2 * (x[12] - x[22]) / span)
      q[.heightMM] = visible * fit(2 * (x[16] - x[26]) / span)
      q[.loft] = visible * fit(2 * (x[17] - x[27]) / width)
    }
    return q
  }

  static func behind(_ result: PortraitAnalysis, club: String) -> SharedImpact? {
    let v = result.values
    guard result.foam == nil, !result.manual, result.model == PortraitAnalysis.version,
      v.count == 12, v.allSatisfy(\.isFinite)
    else { return nil }

    // The zone fallback estimates every delivery component from launch and
    // equipment alone. None is independent evidence for another prediction.
    let source: Source = result.clubFromLaunch == false && result.visibleClubFrames != 0
      ? .estimated : .inferred
    let readings: [Field: Reading] = [
      .mph: .init(v[0], .estimated), .elevation: .init(v[1], .estimated),
      .direction: .init(v[2], .estimated), .speed: .init(v[3], source),
      .loft: .init(v[4], source), .path: .init(v[5], source),
      .face: .init(v[6], source), .attack: .init(v[7], source),
      .lateralMM: .init(v[8], source), .heightMM: .init(v[9], source),
    ]
    let spin = SpinReading(
      source: .estimated, rpm: v[10], axisDegrees: v[11], reason: "Portrait impact model")
    var optical: SpinReading?
    if let check = result.optical, check.count == 3, check.allSatisfy(\.isFinite),
      (0...1).contains(check[2])
    {
      optical = SpinReading(
        source: .optical, rpm: check[0], axisDegrees: check[1], reason: "Portrait optical check")
    }
    let rows = result.track.filter { $0.count == 5 }
    var quality = ball(frames: rows.map { $0[0] }, scores: rows.map { $0[4] },
      residual: result.fitErrorPixels.map { $0 / 3 },
      errors: precision(result.ballPixelErrors, centersOnly: result.centersOnly == true))
    if let visible = result.visibleClubFrames, (0...8).contains(visible) {
      var motion = Double(visible) / 8
      // The independent five-frame approach describes image smoothness.
      // It never supplies a physical club value or replaces a missing track.
      if let approach = result.clubApproach, let diameter = rows.first?[3], diameter > 0 {
        let limit = approach.detector == nil ? 0.16 : 0.32
        motion *= fit(approach.rmsPixels / (diameter * limit))
      }
      for field in Field.allCases.dropFirst(3) { quality[field] = motion }
    }
    return SharedImpact.analyze(
      view: .behind, club: club, readings: SharedImpact.weighted(readings, view: .behind, quality: quality),
      spin: spin, optical: optical)
  }

  private static func sources(_ view: SharedImpact.View, closeMotion: [Bool]?) -> [Field: Source] {
    switch view {
    case .trail:
      return [.lateralMM: .tracked, .heightMM: .tracked]
    case .lead:
      return [.speed: .tracked, .path: .tracked, .face: .projected, .lateralMM: .projected]
    case .close:
      // TrailFit selects the motion regression separately for each output.
      // Its other branch predicts delivery from launch and club alone.
      guard let mask = closeMotion, mask.count == 8 else { return [:] }
      let fields: [Field] = [.speed, .path, .face, .lateralMM, .heightMM, .loft]
      var sources: [Field: Source] = [:]
      for (i, field) in fields.enumerated() where mask[i] { sources[field] = .estimated }
      return sources
    case .behind: return [:]
    }
  }

  static func horizontal(
    _ shot: Shot, closeMotion: [Bool]? = nil, attempt: StrikeAttempt? = nil
  ) -> SharedImpact? {
    guard !shot.capture.demo, shot.portraitClipID == nil, shot.calibration.foam == nil,
      shot.game == nil, shot.sharedImpact == nil,
      shot.error == nil, shot.sourceSignal?.reviewOnly != true,
      let analysis = shot.analysis, let launch = analysis.launch
    else { return nil }
    let view: SharedImpact.View
    switch shot.impactCamera ?? .horizontal {
    case .horizontal: view = .trail
    case .lead: view = .lead
    case .closeTrail: view = .close
    case .swing: return nil
    }
    // During Trail capture the recording owns a snapshot of the selection.
    // Burst captures have an independent immutable equipment field.
    let club = view == .trail ? shot.reference.club : (shot.impactClub ?? "")
    var readings: [Field: Reading] = [
      .mph: .init(launch.mph, .tracked), .elevation: .init(launch.elevation, .tracked),
      .direction: .init(launch.direction, .tracked),
    ]
    if view == .trail, let raw = analysis.clubDelivery, StudySpin.reliable(raw) {
      // DeliveryNet predicts absolute errors, not standard deviations. Only
      // retain angles that passed ClubLab's joint error limits.
      readings[.speed] = .init(raw.speed, .estimated, errorScale: raw.speedError)
      if let pathError = analysis.clubPathError, let attackError = analysis.clubAttackError {
        readings[.path] = .init(raw.path, .estimated, errorScale: pathError)
        readings[.attack] = .init(raw.attack, .estimated, errorScale: attackError)
      }
    }
    if view == .trail, readings[.speed] == nil, let speed = analysis.partialClubMPH,
      let error = analysis.partialClubErrorMPH {
      readings[.speed] = .init(speed, .estimated, errorScale: error)
    }
    if let d = analysis.horizontalDelivery {
      let sources = sources(view, closeMotion: closeMotion)
      if view != .trail {
        readings[.speed] = .init(d.speed, sources[.speed] ?? .inferred)
        readings[.path] = .init(d.path, sources[.path] ?? .inferred)
      }
      // Inferred fields can include an optical constraint. Never reclassify
      // them as separate camera measurements in an unmarked comparison.
      let fields: [(Field, Double?, HorizontalDelivery.Field)] = [
        (.attack, d.attack, .attack), (.face, d.face, .face), (.loft, d.loft, .loft),
        (.lateralMM, d.lateralMM, .lateralMM), (.heightMM, d.heightMM, .heightMM),
      ]
      for (key, value, field) in fields {
        guard let value, readings[key] == nil else { continue }
        let source = d.inferred.contains(field) ? Source.inferred : (sources[key] ?? .inferred)
        readings[key] = .init(value, source)
      }
    }
    let fps = Double(shot.capture.fps)
    let quality: [Field: Double]
    if view == .trail {
      quality = trail(analysis, launch: launch, fps: fps)
    } else if let attempt, attempt.burst.id == shot.id, attempt.burst.close == (view == .close) {
      quality = burst(attempt, launch: launch, fps: fps)
    } else {
      quality = [:]
    }
    return SharedImpact.analyze(
      view: view, club: club, readings: SharedImpact.weighted(readings, view: view, quality: quality),
      spin: analysis.spin,
      opticalOnly: view == .trail && shot.calibration.opticalOnly == true)
  }
}
