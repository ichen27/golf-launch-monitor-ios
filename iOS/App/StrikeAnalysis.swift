import Foundation

#if os(iOS)
extension LiveBall3D {
  /// Use the original frame timestamps in both review surfaces. The solver
  /// stores row-corrected times relative to the first departure frame.
  func replaySamples(_ hits: [SwingObservation], times: [Double]) -> [StrikeSample] {
    hits.compactMap { hit in
      let pts = event + hit.time - readout * ((hit.pixel.y + 0.5) / 540 - 0.5)
      guard hit.usable, (0..<960).contains(hit.pixel.x), (0..<540).contains(hit.pixel.y),
        let time = times.first(where: { abs($0 - pts) < 0.0002 }) else { return nil }
      return StrikeSample(x: hit.pixel.x, y: hit.pixel.y, diameter: hit.diameter ?? 0, time: time)
    }
  }
}
#endif

/// One camera attempt. Scoring is a separate decision by the active game turn.
struct StrikeAttempt {
  #if os(iOS)
    /// The camera and chronological movie tests enter through this same path.
    /// A trigger chooses frames. Only the native result can supply a Lead launch.
    static func fromCamera(_ burst: StrikeCapture, manual: Bool, opticalEnabled: Bool) -> StrikeAttempt {
      var resolved = burst
      if !burst.close && burst.foam == nil {
        resolved.live3D = LiveBall3D.lead(burst, manual: manual)
      }
      return StrikeAttempt(resolved, opticalEnabled: opticalEnabled)
    }
  #endif

  private(set) var burst: StrikeCapture
  mutating func releaseSavedSensorPlanes() { burst.releaseSavedSensorPlanes() }
  #if os(iOS)
    var rtx: RTXReading?
    // Presentation-only estimates. Never feed these into scoring or retained launch data.
    private(set) var leadReplay: LeadReplayFit?
  #endif
  let ballRefinements: Int
  private(set) var leadRefined = false
  var ballFitErrors: SIMD3<Double>?
  var closeTrack: TrailImpact?
  let launch: Launch?
  let club: StrikeClub?
  let horizontalDelivery: HorizontalDelivery?
  // Image-space observations are independent of a fitted club delivery.
  let replayHead: [StrikeSample]
  let optical: StrikeRotation?
  let spin: SpinReading
  let calculated: SpinReading
  let flight: RegulationProjection?

  static func delivery(
    _ burst: StrikeCapture, _ launch: Launch?, _ head: StrikeClub?, optical: SpinReading? = nil
  ) -> HorizontalDelivery? {
    guard let head, let launch, burst.foam == nil else { return nil }
    let club = burst.close ? (burst.closeDriver ? "Driver" : "7 iron") : (burst.club ?? "")
    return HorizontalDelivery.fit(
      launch: launch, club: club, speed: head.speedMPS / 0.44704, path: head.pathDeg,
      attack: nil, face: head.faceDeg, loft: head.loftDeg, lateralMM: head.lateralMM,
      heightMM: head.heightMM, source: burst.close ? "Trail impact" : "Lead projected edge",
      opticalSpin: optical, projectedEdge: !burst.close)
  }

  var readings: [String: Any] {
    var values = [String: Any]()
    values["ballRefinements"] = ballRefinements
    if leadRefined { values["ballRefinementSource"] = "Lead RTX" }
    #if os(iOS)
      if let leadReplay, let data = try? JSONEncoder().encode(leadReplay) {
        values["leadReplay"] = try? JSONSerialization.jsonObject(with: data)
      }
      if let live = burst.live3D {
        values["ballModel"] = live.model
        values["ballIssue"] = live.issue
        if live.addressCheck != nil { values["ballRefinementSource"] = "Pre-impact silhouette" }
      }
    #endif
    values["woodProbability"] = club?.woodProbability
    values["clubImageConfidence"] = club?.imageConfidence
    values["ballMPH"] = launch?.mph
    values["launchDegrees"] = launch?.elevation
    values["directionDegrees"] = launch?.direction
    values["impactSeconds"] = launch?.impactSeconds
    values["clubSpeedMPS"] = club?.speedMPS
    values["pathDegrees"] = club?.pathDeg
    if burst.close {
      values["estimatedFaceDegrees"] = club?.faceDeg
      values["estimatedLateralMM"] = club?.lateralMM
      values["estimatedHeightMM"] = club?.heightMM
      values["estimatedLoftDegrees"] = club?.loftDeg
      values["trailFitVersion"] = TrailFit.current?.version
    } else {
      values["edgeDegrees"] = club?.faceDeg
      values["edgeOffsetMM"] = club?.lateralMM
    }
    if let delivery = horizontalDelivery {
      values["deliverySource"] = delivery.source
      values["estimatedAttackDegrees"] = delivery.attack
      values["deliveryInferred"] = delivery.inferred.map(\.rawValue).sorted()
      values["opticalDelivery"] = delivery.usesOpticalSpin
      // The visible Lead edge has a different origin from face-center contact.
      if delivery.inferred.contains(.face) { values["estimatedFaceDegrees"] = delivery.face }
      if delivery.inferred.contains(.loft) { values["estimatedLoftDegrees"] = delivery.loft }
      if delivery.inferred.contains(.lateralMM) { values["estimatedLateralMM"] = delivery.lateralMM }
      if delivery.inferred.contains(.heightMM) { values["estimatedHeightMM"] = delivery.heightMM }
    }
    if !replayHead.isEmpty || burst.isUltraWideLead {
      values["clubPoints"] = replayHead.map {
        ["x": $0.x, "y": $0.y, "time": $0.time, "width": $0.diameter]
      }
    }
    values["calculatedSpinRPM"] = calculated.rpm
    values["calculatedAxisDegrees"] = calculated.axisDegrees
    values["calculatedSource"] = calculated.reason
    values["spinRPM"] = spin.rpm
    values["axisDegrees"] = spin.axisDegrees
    values["spinSource"] = spin.source.rawValue
    values["spinDetails"] = spin.reason
    values["carryYards"] = flight?.carryYards
    values["sideYards"] = flight?.sideYards
    return values
  }

  // Texture and local brightness affect the apparent resting-ball diameter.
  // Extract a few scale cues before discarding the pre-impact frames.
  static func scaleFeatures(_ burst: StrikeCapture, _ launch: StrikeLaunch) -> [Double]? {
    scaleFeatures(burst, elevation: launch.elevationDeg)
  }

  static func scaleFeatures(_ burst: StrikeCapture, elevation: Double) -> [Double]? {
    guard let ball = burst.samples.first, let frame = burst.frames.first,
      frame.pixels.count == burst.width * burst.height, (10...40).contains(ball.diameter)
    else { return nil }
    let r = ball.diameter / 2
    var values = [Double]()
    for y in max(0, Int(ball.y - r))...min(burst.height - 1, Int(ball.y + r)) {
      for x in max(0, Int(ball.x - r))...min(burst.width - 1, Int(ball.x + r)) {
        if hypot(Double(x) - ball.x, Double(y) - ball.y) < 0.75 * r {
          values.append(Double(frame.pixels[y * burst.width + x]))
        }
      }
    }
    guard !values.isEmpty else { return nil }
    let mean = values.reduce(0, +) / Double(values.count)
    let spread = sqrt(values.reduce(0) { $0 + ($1 - mean) * ($1 - mean) } / Double(values.count))
    let texture = min(1, spread / 32)
    let light = (mean - 180) / 60
    return [1, 16 / ball.diameter, texture, light, texture * light, elevation / 30]
  }

  init(_ burst: StrikeCapture, opticalEnabled: Bool = false,
    leadEvidence: StrikeBallML.LeadEvidence? = nil) {
    self.burst = burst  // Persist original positions and sensor times for independent replay.
    #if os(iOS)
      if burst.isUltraWideLead,
        burst.live3D?.model != LiveBall3D.temporalVersion || burst.live3D?.leadOptics != burst.leadOptics
          || burst.live3D?.shotID != burst.id {
        optical = nil
        launch = nil
        ballRefinements = 0
        club = nil
        horizontalDelivery = nil
        replayHead = []
        calculated = .none("0.5× Lead measurement unavailable for this burst.")
        spin = calculated
        flight = nil
        return
      }
      if let native = burst.live3D, burst.foam == nil, !burst.close {
        let solved = native.launch
        launch = solved
        ballRefinements = native.addressCheck == nil ? 0 : 1
        let impact = solved.map {
          StrikeLaunch(speedMPS: $0.mph * 0.44704, elevationDeg: $0.elevation,
            azimuthDeg: $0.direction, impactSeconds: $0.impactSeconds,
            medianPixelError: $0.medianPixelError)
        }
        // The independently observed edge is useful in 3D review. Never
        // substitute a projected edge or an old speed fit for ball motion.
        var observed = burst
        if let rest = burst.samples.first {
          let samples = native.detections.compactMap { hit -> StrikeSample? in
            let pts = hit.time - native.readout * ((hit.pixel.y + 0.5) / 540 - 0.5)
            guard let frame = burst.frames.first(where: { abs($0.time - pts) < 0.0002 }),
              frame.time > rest.time else { return nil }
            return StrikeSample(x: hit.pixel.x, y: hit.pixel.y, diameter: hit.diameter, time: frame.time)
          }
          let measured: StrikeSample
          if native.model == LiveBall3D.mainVersion, let fit = native.addressCheck {
            measured = StrikeSample(x: fit.fitted.x, y: fit.fitted.y,
              diameter: fit.fittedDiameter, time: rest.time)
          } else { measured = rest }
          observed.samples = [measured] + samples
        }
        if let heads = native.clubObservations {
          replayHead = native.replaySamples(heads, times: burst.frames.map(\.time))
        } else {
          replayHead = burst.isUltraWideLead ? [] : StrikeClub.replayPoints(observed, launch: impact)
        }
        leadReplay = LeadReplayFit(burst: burst, head: replayHead)
        club = nil
        horizontalDelivery = nil
        calculated = native.estimatedSpin
        optical = opticalEnabled && !burst.isUltraWideLead
          ? impact.flatMap { StrikeRotation.measure(observed, launch: $0) } : nil
        if let optical {
          spin = SpinReading(source: .optical, rpm: optical.rpm, axisDegrees: optical.axisDeg,
            reason: "Optical markers")
        } else {
          spin = calculated
        }
        flight = native.projection(spin: spin)
        return
      }
    #endif
    if burst.foam != nil {
      // The impact fits assume regulation equipment. Keep foam as an
      // unscored detection and replay check, even with a long track.
      optical = nil
      launch = nil
      ballRefinements = 0
      club = nil
      horizontalDelivery = nil
      replayHead = StrikeClub.replayPoints(burst, launch: nil)
      calculated = .none("Foam practice · Detection only")
      spin = calculated
      flight = nil
      return
    }
    if burst.close {
      // Close uses different optics, club projections and a plain ball.
      // Never run a front-trained CNN or the optical marker fallback here.
      optical = nil
      ballRefinements = 0
      let raw = burst.launch
      let model = TrailFit.current.map { burst.closeDriver ? $0.driver : $0.iron }
      launch = raw.map {
        Launch(
          mph: $0.speedMPS * (model?.speedScale ?? 1) / 0.44704,
          elevation: $0.elevationDeg, direction: $0.azimuthDeg,
          impactSeconds: $0.impactSeconds, medianPixelError: $0.medianPixelError)
      }
      let tracked = raw.flatMap { TrailImpact.measure(burst, launch: $0) }
      ballFitErrors = raw?.fitErrors
      closeTrack = tracked
      let pair = raw.flatMap { estimate in
        model?.resolve(burst, launch: estimate, track: tracked)
      }
      club = pair?.0
      replayHead = tracked?.points ?? StrikeClub.replayPoints(burst, launch: raw)
      horizontalDelivery = Self.delivery(burst, launch, club)
      // This fit is calibrated for the close mount and the observed club motion.
      // Never replace it (or a rejected result) with the general impact law.
      calculated = pair?.1
        ?? .none(model == nil ? "Close calibration unavailable." : "Insufficient club evidence.")
      spin = calculated
      if let launch, let rpm = spin.rpm, let axis = spin.axisDegrees {
        flight = RegulationFlight.flight(
          .init(
            mph: launch.mph, elevation: launch.elevation, direction: launch.direction, rpm: rpm,
            axis: axis),
          optical: false)
      } else {
        flight = nil
      }
      return
    }
    let raw = burst.launch
    let refined: StrikeCapture
    if !opticalEnabled, let raw, let leadEvidence,
      let candidate = StrikeBallML.refineLead(burst, evidence: leadEvidence, original: raw)
    {
      refined = candidate
      leadRefined = true
    } else {
      refined = StrikeBallML.refine(burst)
    }
    let changed = zip(burst.samples, refined.samples).filter {
      $0.x != $1.x || $0.y != $1.y || $0.diameter != $1.diameter
    }.count
    ballRefinements = changed
    let estimate = changed == 0 ? raw : refined.launch
    ballFitErrors = estimate?.fitErrors
    // Keep the scale, club and marker models in their original coordinate system.
    // Their training assumed unmodified ball contours and timestamps.
    let (head, points) = StrikeClub.observed(burst, launch: raw)
    let delivery = StrikeFit.current?.refine(head, raw, tilt: burst.tilt) ?? head
    club = StrikeClubML.refine(burst, delivery, raw)
    replayHead = points
    let correctedScale = refined.samples.first?.diameter != burst.samples.first?.diameter
    launch = estimate.map {
      let ratio = correctedScale ? 1.0 : (StrikeFit.current?.scale(burst, $0) ?? 1)
      let speed = StrikeDeliveryML.speed($0, ratio: ratio, burst: burst)
      return Launch(
        mph: speed / 0.44704, elevation: $0.elevationDeg, direction: $0.azimuthDeg,
        impactSeconds: $0.impactSeconds, medianPixelError: $0.medianPixelError)
    }
    optical =
      opticalEnabled ? (raw ?? estimate).flatMap { StrikeRotation.measure(burst, launch: $0) } : nil
    // Retain the independent prediction for paired marked/unmarked audits.
    // A supported optical reading always controls the displayed flight.
    let unmarked = Self.delivery(burst, launch, club)
    if let launch {
      // The calibrated Lead models consume path, speed, projected face and
      // contact directly. Preserve their input conventions and prefer them to
      // a dry impact calculation. Launch alone is the last resort.
      let fromClub = StrikeDeliveryML.spin(launch, head: club, burst: burst)
        ?? StrikeFit.current?.predict(launch, head, requiresClub: true)
      let prior = fromClub ?? StrikeFit.current?.predict(launch, nil)
        ?? SpinModels.current?.estimate(launch)
        ?? .none("No supported spin estimate.")
      calculated = StrikeDeliveryML.refineSpin(prior, launch: launch, head: club, burst: burst)
    } else {
      calculated = .none("No reliable launch.")
    }
    if let optical {
      spin = SpinReading(
        source: .optical, rpm: optical.rpm, axisDegrees: optical.axisDeg,
        reason: "Optical markers")
      // Rotation can constrain delivery without leaking the observed spin into
      // the independent calculated prediction used in marked-ball audits.
      horizontalDelivery = Self.delivery(burst, launch, club, optical: spin) ?? unmarked
    } else {
      spin = calculated
      horizontalDelivery = unmarked
    }
    if let launch, let rpm = spin.rpm, let axis = spin.axisDegrees {
      flight = RegulationFlight.flight(
        .init(
          mph: launch.mph, elevation: launch.elevation, direction: launch.direction,
          rpm: rpm, axis: axis), optical: spin.source == .optical)
    } else {
      flight = nil
    }
  }
}

/// Optional regressions trained on predictions from rendered shots. No training
/// labels or reference club data are inputs. Prefer the richest supported branch.
struct StrikeFit: Decodable {
  struct Branch: Decodable {
    let count: Int
    let rpm, axis: [Double]
  }
  let version: Int
  let branches: [Branch]
  let scaleWeights: [Double]
  let clubWeights: [String: [Double]]

  // These residuals compensate for projecting a descending head onto a
  // horizontal plane. They require an independently resolved ball launch.
  func refine(_ club: StrikeClub?, _ launch: StrikeLaunch?, tilt: Double) -> StrikeClub? {
    guard let club, let launch, (45...65).contains(tilt),
      (15...82).contains(launch.speedMPS), (3...45).contains(launch.elevationDeg),
      abs(launch.azimuthDeg) < 16
    else { return nil }
    let v = launch.speedMPS / 50
    let e = launch.elevationDeg / 25
    let a = launch.azimuthDeg / 10
    let s = club.speedMPS / 40
    let p = club.pathDeg / 10
    let t = (58 - tilt) / 13
    let n = Double(club.points.count - 4)
    let x = [1, v, e, a, s, p, e * e, s * e, v * s, t, t * e, t * v, n, n * e, n * s]
    func delta(_ key: String, _ limit: Double) -> Double {
      guard let weights = clubWeights[key], weights.count == x.count else { return 0 }
      let y = zip(weights, x).reduce(0.0) { $0 + $1.0 * $1.1 }
      return abs(y) <= limit ? y : 0
    }
    return StrikeClub(
      speedMPS: club.speedMPS + delta("club_mps", 4), pathDeg: club.pathDeg + delta("path_deg", 10),
      faceDeg: club.faceDeg, lateralMM: club.lateralMM.map { $0 + delta("lateral_mm", 18) },
      points: club.points, edgeFit: club.edgeFit)
  }

  func scale(_ capture: StrikeCapture, _ launch: StrikeLaunch) -> Double {
    guard let x = StrikeAttempt.scaleFeatures(capture, launch), x.count == scaleWeights.count,
      let d = capture.samples.first?.diameter, (13...23).contains(d)
    else { return 1 }
    let correction = zip(x, scaleWeights).reduce(0.0) { $0 + $1.0 * $1.1 }
    return abs(correction) < 0.06 ? 1 + correction : 1
  }
  static let current: StrikeFit? = {
    guard let data = try? Data(contentsOf: Assets.file("../Experimental/StrikeFit.json")),
      let fit = try? JSONDecoder().decode(StrikeFit.self, from: data), fit.version == 1
    else { return nil }
    return fit
  }()

  /// Keep feature ordering identical between development, export and inference.
  static func features(_ launch: Launch, _ head: StrikeClub?) -> [Double] {
    let v = launch.mph * 0.44704 / 50
    let e = launch.elevation / 25
    let a = launch.direction / 10
    var x = [1.0, v, e, a, v * e, e * e, v * v, a * e, a * v]
    if let head {
      let speed = head.speedMPS / 40
      let p = head.pathDeg / 10
      x += [speed, p, p * e, p * v, speed * e]
      if let face = head.faceDeg {
        let f = face / 10
        x += [f, f * e, f * v]
        if let impact = head.lateralMM { x += [impact / 20, impact * v / 20] }
      }
    }
    return x
  }

  func predict(_ launch: Launch, _ head: StrikeClub?, requiresClub: Bool = false) -> SpinReading? {
    guard version == 1, (25...185).contains(launch.mph), (3...45).contains(launch.elevation),
      abs(launch.direction) <= 16
    else { return nil }
    let x = Self.features(launch, head)
    // Export order is not a measure of how much evidence a branch uses.
    for branch in branches.sorted(by: { $0.count > $1.count }) {
      guard [9, 14, 17, 19].contains(branch.count), branch.count <= x.count else { continue }
      if requiresClub && branch.count == 9 { continue }
      guard branch.rpm.count == branch.count, branch.axis.count == branch.count else { continue }
      func dot(_ weights: [Double]) -> Double { zip(weights, x).reduce(0) { $0 + $1.0 * $1.1 } }
      let rate = dot(branch.rpm)
      let axis = dot(branch.axis)
      guard (500...13000).contains(rate), abs(axis) <= 50 else { continue }
      let source = [
        9: "launch", 14: "club path", 17: "path and face", 19: "path, face and contact",
      ]
      return SpinReading(
        source: .estimated, rpm: rate, axisDegrees: axis,
        reason: "Synthetic estimate · \(source[branch.count] ?? "launch")")
    }
    return nil
  }
}
