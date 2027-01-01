import AVFoundation
import Foundation
import simd

/// A separate, reproducible analysis. Never a game input. Source pixels and
/// model-dependent camera coordinates remain accessible even without a heading.
struct SwingReconstruction: Codable {
  static let current = 1
  let version: Int
  let shotID: UUID
  let trialID: UUID?
  var flightModel: String?
  var weightsSHA256: String?
  var flightIssue: String?
  let position: StereoCalibration.Position
  let club: String
  let space: SwingSpace
  let eventSeconds: Double
  let rowReadoutSeconds: Double
  let ballObservations, headObservations: [SwingObservation]
  let airborne: AirborneTrack?
  let shaft: ClubTrack3D?
  let skeleton: [GolferFrame]
  let sampledFrames: Int
  let originalBallCount: Int
  let notes: [String]
  let flightDepthUncertain: Bool?
  let target: TargetTracks?
  let conventions: [String: String]

  /// Duplicate only the numeric trajectories for analysis in mat coordinates.
  /// The associated camera samples carry the source pixels and weights.
  struct TargetTracks: Codable {
    struct Sample: Codable {
      let time: Double
      let meters: V3
    }
    struct Pose: Codable {
      let time: Double
      let joints: [String: V3]
    }
    let ball, head, grip: [Sample]
    let body: [Pose]

    init?(space: SwingSpace, flight: AirborneTrack?, club: ClubTrack3D?, poses: [GolferFrame]) {
      guard let heading = space.forward else { return nil }
      func convert(_ p: SwingPoint) -> V3 { space.coordinates(p.position, toward: heading) }
      func sample(_ p: SwingPoint) -> Sample { Sample(time: p.time, meters: convert(p)) }
      ball = flight?.points.map(sample) ?? []
      head = club?.heads.map(sample) ?? []
      grip = club?.grips.map(sample) ?? []
      body = poses.map { Pose(time: $0.time, joints: $0.joints.mapValues(convert)) }
    }
  }

  var launchMPH: Double? { flightIssue != nil ? nil : airborne.map { simd_length($0.velocity) / 0.44704 } }
  var elevation: Double? {
    guard flightIssue == nil, let v = airborne?.velocity else { return nil }
    return atan2(simd_dot(v, space.up), simd_length(simd_cross(v, space.up))) * 180 / .pi
  }
  var direction: Double? {
    guard flightIssue == nil, let v = airborne?.velocity, let d = space.world(space.origin + v) else { return nil }
    return atan2(d.y, d.x) * 180 / .pi
  }

  /// For visualization only. Camera-forward is labeled separately from target aim.
  var displayHeading: V3 {
    if let heading = space.forward { return heading }
    let z = V3(0, 0, 1)
    let flat = z - space.up.z * space.up
    return simd_length(flat) > 0.001 ? simd_normalize(flat) : V3(1, 0, 0)
  }

  static func combine(_ input: SwingInputs, frames: SwingFrames, space: SwingSpace) -> Self {
    let observations: [SwingObservation]
    let ball: AirborneTrack?
    if let live = input.live3D {
      // A saved no-read remains a no-read. Never rerun the detector, patch
      // continuation or depth fit when the original native decision exists.
      observations = live.observations
      ball = live.airborne
    } else {
      observations = input.position == .behind
        ? BallContinuation.extend(input.balls, frames: frames.patches, readout: input.readout)
        : input.balls
      ball = AirborneTrack.fit(observations, in: space)
    }
    let poses = frames.body.finish()
    let heads = frames.supplement(input.heads, poses: poses, space: space, readout: input.readout)
    let shaft = ClubTrack3D.fit(heads, body: poses, club: input.club, space: space)
    var notes = input.notes
    if let issue = input.live3D?.issue {
      notes.append(issue)
    } else if ball == nil {
      notes.append(input.balls.count < 4 ? "Too few timed ball centers." : "Airborne depth was uncertain.")
    }
    if poses.isEmpty {
      notes.append("No stable full-body pose. Include one golfer and both feet in the frame.")
    }
    if shaft == nil {
      notes.append(heads.isEmpty ? "No supported clubhead track." :
        "Could not resolve the shaft from the clubhead and wrists.")
    }
    if space.forward == nil { notes.append("No target line. View is camera-relative.") }
    return Self(version: current, shotID: input.id, trialID: input.trialID,
      flightModel: input.live3D?.model, weightsSHA256: input.live3D?.weightsSHA256,
      flightIssue: input.live3D?.issue, position: input.position, club: input.club, space: space,
      eventSeconds: input.event, rowReadoutSeconds: input.readout,
      ballObservations: observations, headObservations: heads, airborne: ball, shaft: shaft,
      skeleton: poses, sampledFrames: frames.sampled, originalBallCount: input.balls.count, notes: notes,
      flightDepthUncertain: ball?.lowConfidence,
      target: TargetTracks(space: space, flight: ball, club: shaft, poses: poses),
      conventions: [
        "time": "Seconds relative to eventSeconds on the source clock. Event may differ from contact.",
        "pixel": "Unrotated 960 x 540 Main, pixel centers from top left.",
        "camera": "Meters right, up, optical forward from Main. Velocity in m/s.",
        "target": "Meters downrange, right, above mat from the floor under the ball. Requires aim.",
        "calibrationSource": input.source.lowercased(),
        "depth": input.source + " setup, single-view motion estimates. For review only.",
        "body": "Pose scale assumes a planted ankle 0.08 m above the mat.",
        "confidence": "Detector score or tracking weight. Burst ball 0.8 and archived head 0.75 are fixed weights."
      ])
  }
}

struct SwingInputs {
  let id: UUID
  let club: String
  let trialID: UUID?
  let position: StereoCalibration.Position
  let source: String
  let event, readout: Double
  let balls, heads: [SwingObservation]
  let notes: [String]
  let live3D: LiveBall3D?

  init(id: UUID, club: String, mount: StereoCalibration, event: Double, readout: Double,
    balls: [SwingObservation], heads: [SwingObservation], notes: [String] = []) {
    self.id = id
    self.club = club
    trialID = mount.trial.id
    position = mount.position
    source = mount.trial.sourceName
    self.event = event
    self.readout = readout
    self.balls = balls
    self.heads = heads
    self.notes = notes
    live3D = nil
  }

  init(id: UUID, club: String, live: LiveBall3D, heads: [SwingObservation], notes: [String] = []) {
    self.id = id
    self.club = club
    trialID = live.trialID
    position = live.position
    source = live.restScale == nil ? live.calibration : "Resting ball"
    event = live.event
    readout = live.readout
    balls = live.observations
    self.heads = heads
    if let scale = live.restScale {
      self.notes = notes + [String(format: "Stationary ball refined lens height from %.1f to %.1f cm.",
        scale.manualMeters * 100, scale.heightMeters * 100)]
    } else {
      self.notes = notes + (live.trialID == nil ? ["Lens height entered manually."] : [])
    }
    live3D = live
  }

  static func sensor(_ upright: Pixel) -> Pixel { Pixel(upright.y, 539 - upright.x) }

  static func point(_ p: Pixel, at time: Double, event: Double, readout: Double,
    confidence: Double, diameter: Double? = nil) -> SwingObservation? {
    let t = time - event + readout * ((p.y + 0.5) / 540 - 0.5)
    let item = SwingObservation(time: t, pixel: p, confidence: confidence, diameter: diameter)
    return item.usable && abs(t) < 2 ? item : nil
  }

  // Detections from both existing movie estimators already include row timing.
  static func detections(_ rows: [Detection], event: Double) -> [SwingObservation] {
    rows.compactMap { point($0.pixel, at: $0.time, event: event, readout: 0,
      confidence: $0.probability, diameter: $0.diameter > 0 ? $0.diameter : nil) }
  }

  static func behind(_ clip: FullSwingClip, mount: StereoCalibration?) async throws -> Self {
    guard !clip.mountChanged, !clip.interrupted, !clip.capture.demo, clip.capture.fps == 240,
      clip.viewpoint == .trailArm, clip.mount == .portrait, clip.continuous == nil,
      let clock = clip.clock, !clock.seconds.isEmpty else {
      throw Issue("This clip needs a stationary Behind setup and a single timed swing.")
    }
    let result = PortraitAnalysis.saved(clip)
    let event: Double
    if let result, clock.seconds.indices.contains(result.frame) { event = clock.seconds[result.frame] }
    else if let hint = clip.automatic?.offsetSeconds, hint.isFinite,
      hint >= 0, hint <= clock.seconds.last! { event = hint }
    else { throw Issue("Select an impact frame in clip review to locate this swing.") }
    var balls = [SwingObservation](), heads = [SwingObservation](), notes = [String]()
    let scan = clip.configuredReadoutSeconds ?? 0
    guard abs(scan) <= 1.0 / 240 else { throw Issue("Unsupported sensor row timing.") }
    if let result, let live = result.live3D {
      guard live.verifiedSpace(for: clip.id, at: .behind, mount: mount) != nil,
        abs(event - live.event) < 0.0001, abs(live.readout - scan) < 1e-6 else {
        throw Issue("The saved Behind measurement does not match the clip.")
      }
      if result.manual { notes.append("Impact frame selected manually.") }
      if result.timingUncertain == true { notes.append("The original impact time was uncertain.") }
      if let strike = result.strike, !strike.supported { notes.append(strike.summary) }
      // Native observations already use full-sensor coordinates and clock.
      // Decode only the pre-impact approach, without a legacy launch crop.
      if let space = live.space, let address = space.project(space.rest),
        let path = try? await ClubTrack.decode(clip.movie, ball: address,
          impact: live.launch?.impactSeconds ?? event, portrait: true) {
        heads = path.delivery.filter { !$0.interpolated }.compactMap {
          point($0.point, at: $0.time, event: event, readout: scan, confidence: 0.75)
        }
      }
      return Self(id: clip.id, club: clip.club, live: live, heads: heads, notes: notes)
    }
    guard let mount, mount.position == .behind else { throw Issue("Missing Behind camera setup.") }
    if let result, let geometry = try? PortraitGeometry(clip),
      let window = try? PortraitMovie.window(at: result.frame, times: clock.seconds, foam: clip.foam != nil) {
      let dots = try geometry.foamDetections(result.track, times: clock.seconds[window])
      balls = detections(dots, event: event)
      if let trace = await ClubReplay.portrait(clip, result: result, geometry: geometry) {
        heads = trace.samples.filter { !$0.interpolated }.compactMap {
          point(sensor($0.point), at: $0.time, event: event, readout: scan, confidence: 0.75)
        }
      }
      if result.manual { notes.append("Impact frame selected manually.") }
      if result.measurementWithheld { notes.append("The original shot withheld a reading. Timing or contact is uncertain.") }
    } else { notes.append("Using trigger timing without a usable ball analysis.") }
    return Self(id: clip.id, club: clip.club, mount: mount, event: event, readout: scan,
      balls: balls, heads: heads, notes: notes)
  }

  static func trailWindow(_ signal: CaptureSource?, event: Double, end: Double) -> Bool {
    guard signal == .motion || signal == .assisted else { return true }
    return abs(end - event - 0.23) <= 0.055
  }

  static func trail(_ shot: Shot, mount: StereoCalibration?) async throws -> Self {
    if let analysis = shot.analysis, let live = analysis.live3D {
      guard !shot.capture.demo, shot.capture.fps == 240,
        live.verifiedSpace(for: shot.id, at: .trail, mount: mount, camera: shot.calibration) != nil,
        analysis.times.contains(where: { abs($0 - live.event) < 0.0025 }),
        abs(live.readout - shot.calibration.readout) < 1e-6 else {
        throw Issue("The saved Trail measurement does not match the video.")
      }
      let track = await ClubReplay.load(shot, launch: live.launch, firstDetection: analysis.track.first?.time)
      let heads = track.samples.filter { !$0.interpolated }.compactMap {
        point($0.point, at: $0.time, event: live.event, readout: live.readout, confidence: 0.75)
      }
      return Self(id: shot.id, club: shot.reference.club, live: live, heads: heads)
    }
    guard !shot.capture.demo, shot.capture.fps == 240, let mount, mount.position == .trail,
      let a = shot.analysis, let first = a.track.first,
      let start = a.times.first, let end = a.times.last, start.isFinite, end.isFinite else {
      throw Issue("This Trail shot has no timed departure.")
    }
    let event = a.launch?.impactSeconds ?? first.time
    let scan = shot.calibration.readout
    guard event.isFinite, event >= start - 0.03, event <= end, abs(scan) <= 1.0 / 240 else {
      throw Issue("The Trail timing is outside the saved recording.")
    }
    guard trailWindow(shot.sourceSignal, event: event, end: end) else {
      throw Issue("The ball track falls outside the detected swing. Check the original video.")
    }
    let track = await ClubReplay.load(shot, launch: a.launch, firstDetection: first.time)
    let heads = track.samples.filter { !$0.interpolated }.compactMap {
      point($0.point, at: $0.time, event: event, readout: scan, confidence: 0.75)
    }
    return Self(id: shot.id, club: shot.reference.club, mount: mount, event: event, readout: scan,
      balls: detections(a.track, event: event), heads: heads)
  }

  static func impact(_ impact: SavedImpact, data: Data, mount: StereoCalibration?) throws -> Self {
    let m = impact.metadata
    guard let id = UUID(uuidString: impact.id.lastPathComponent), m.stereo?.trial.id == mount?.trial.id,
      !m.detections.isEmpty, m.timesSeconds.indices.contains(impact.departure) else {
      throw Issue("This burst has no matching camera setup and departure.")
    }
    let event = m.timesSeconds[impact.departure]
    let scan = m.assumedReadoutSeconds ?? 0
    guard abs(scan) <= 1.0 / 240 else { throw Issue("Invalid sensor row timing.") }
    let dots = m.detections.compactMap { value in
      point(Pixel(value.x, value.y), at: value.time, event: event, readout: scan,
        confidence: 0.8, diameter: value.diameter.flatMap { $0 > 0 ? $0 : nil })
    }
    // A missing temporal measurement must not trigger the historical
    // single-lens club recovery on a new Ultra Wide capture.
    if m.leadOptics?.isUltraWide == true, m.live3D?.model != LiveBall3D.temporalVersion {
      throw Issue("The saved 0.5× measurement is missing.")
    }
    let track = m.live3D?.clubObservations != nil ? [] :
      (m.estimates.clubPoints ?? impact.recoveredHead(in: data))
    let heads = track.compactMap {
      point(Pixel($0.x, $0.y), at: $0.time, event: event, readout: scan, confidence: 0.75)
    }
    let notes = scan == 0 ? [] : ["Burst row timing is an estimate."]
    if let live = m.live3D {
      guard m.close != true, live.leadOptics == (m.leadOptics?.isUltraWide == true ? m.leadOptics : nil),
        live.verifiedSpace(for: id, at: .lead, mount: mount) != nil,
        abs(event - live.event) < 0.0001, abs(live.readout - scan) < 1e-6 else {
        throw Issue("The saved Lead measurement does not match this burst.")
      }
      return Self(id: id, club: m.club ?? "", live: live,
        heads: live.clubObservations ?? heads, notes: notes)
    }
    guard let mount, mount.position == (m.close == true ? .closeTrail : .lead) else {
      throw Issue("Missing matching burst setup.")
    }
    return Self(id: id, club: m.club ?? "", mount: mount, event: event, readout: scan,
      balls: dots, heads: heads, notes: notes)
  }
}
