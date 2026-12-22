import Foundation
import SwiftUI

/// Review can update this estimate without changing the movie, sidecar or a scored launch.
struct PortraitAnalysis: Codable {
  let clipID: UUID
  let model: String
  let frame: Int
  let manual: Bool
  let addressRefined: Bool
  let values: [Double]
  let track: [[Double]]
  let optical: [Double]?
  let flight: RegulationProjection?
  var clubFromLaunch: Bool?
  #if os(iOS)
    // Absent on older estimates, manual analysis and non-RTX camera paths.
    var strike: BehindStrike?
    var live3D: LiveBall3D?
    var rtx: RTXReading?
    var rtxDetector: Bool?
    // Capture-only practice has no game Shot. Freeze its validated estimate
    // with the clip, keeping the unmodified camera flight for comparison.
    var rtxPracticeFlight: RegulationProjection?

    var hasLaunchFit: Bool {
      launchOnly && !manual && !measurementWithheld && !track.isEmpty
        && values.count == 3 && values.allSatisfy(\.isFinite)
        && (1...230).contains(values[0]) && values[1] > 0 && values[1] < 90
        && abs(values[2]) < 45
    }

    // A ball-only fit can support a separate spin estimate for review. It
    // never supplies a flight, game launch, simulated carry or club fallback.
    func reviewSpin(_ clip: FullSwingClip) -> Double? {
      guard hasLaunchFit, rtxDetector == true, clip.id == clipID,
        model == Self.version(for: clip), Self.supportsRTX(clip),
        !clip.capture.slowShutter, !clip.capture.demo, !clip.interrupted, !clip.mountChanged,
        clip.automatic?.detectedAt != nil, clip.automatic?.reviewOnly != true,
        let rtx, rtx.club == clip.club, rtx.view == "behind", let tee = clip.teeMM,
        rtx.teeMM == Double(tee), (0...1).contains(rtx.registration),
        RTXReading.supported(balls: rtx.balls, heads: rtx.heads, view: rtx.view),
        let rpm = rtx.estimates["spin_rpm"], (0...16000).contains(rpm),
        let axis = rtx.estimates["axis_deg"], abs(axis) <= 90,
        rtx.agrees(.init(mph: values[0], elevation: values[1], direction: values[2],
          rpm: rpm, axis: axis))
      else { return nil }
      return rpm
    }

    mutating func freezePracticeFlight(_ clip: FullSwingClip) {
      guard rtxDetector == true, let rtx, !launchOnly, !manual, !track.isEmpty,
        clipID == clip.id, model == Self.version, clip.automatic?.detectedAt != nil,
        let flight = projection, let tee = clip.teeMM, rtx.teeMM == Double(tee),
        RTXReading.supported(balls: rtx.balls, heads: rtx.heads, view: rtx.view),
        Self.supportsRTX(clip) else { return }
      var setup = Calibration.initial
      setup.tee = Double(tee) / 1000
      var shot = Shot(id: clip.id, calibration: setup, capture: clip.capture,
        reference: Reference(club: clip.club), rangeFlight: flight, portraitClipID: clip.id)
      // Run the same selection and fallback checks as a scored Behind shot.
      // No round, score or Shot record is created in capture-only mode.
      shot.freezePortraitImpact(self, clip: clip)
      shot.applyRTX(rtx)
      if shot.rtx?.used == true { rtxPracticeFlight = shot.rangeFlight }
    }
  #endif
  // Foam values contain just the three fitted ball quantities. Club and
  // simulated regulation outputs stay separate from the recorded launch.
  var foam: Analysis?
  var refinedFoamBall: Pixel?
  var launchOnly: Bool { model == Self.launchVersion || model == "trail-arm-ball-v2" || model == "trail-arm-ball-v1" }
  var measurementWithheld: Bool {
    #if os(iOS)
      if strike?.supported == false || live3D?.issue != nil { return true }
    #endif
    return timingUncertain == true
  }

  var projection: RegulationProjection? {
    if launchOnly || measurementWithheld { return nil }
    if let foam { return foam.regulationProjection }
    return flight
  }

  static let foamVersion = "trail-arm-foam-v1"
  static let launchVersion = "trail-arm-ball-v3"
  static func version(for clip: FullSwingClip) -> String {
    if clip.foam != nil { return foamVersion }
    return PortraitGeometry.clubKey(clip.club) == nil ? launchVersion : version
  }

  var clubApproach: PortraitClubTrace.Approach?
  var fitErrorPixels: Double?
  var ballPixelErrors: SIMD3<Double>?
  var visibleClubFrames: Int?
  var centersOnly: Bool?
  // Historical correction v1 is never consumed by projection or gameplay.
  var historyV1: [Double]?
  // Keep the recovered track for visual review without feeding an uncertain
  // impact time to the game, the flight projection or shared delivery.
  var timingUncertain: Bool?
  var contact: PortraitContact?

  static func requiresTimingReview(hint: Double?, frameTime: Double, prolonged: Bool) -> Bool {
    if prolonged { return true }
    guard let hint else { return false }
    // Permit adjacent sensor frames of disagreement plus rounding to the
    // nearest frame. The regulation model requires a 240 Hz burst.
    return abs(frameTime - hint) * 240 > 1.5
  }

  static let version = "trail-arm-v7"
  static var directory: URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appending(path: "Portrait")
  }
  // Legacy solver availability is only for manual studies, demos and foam.
  static var available: Bool {
    FileManager.default.fileExists(atPath: directory.appending(path: "PortraitSolver.bin").path)
  }

  #if os(iOS)
    static var nativeAvailable: Bool {
      FlightDetector.installed != nil && RTXPack.temporalDirectory != nil
    }
    static func liveAvailable(foam: Bool) -> Bool { foam ? available : nativeAvailable }
  #endif

  static func url(_ clip: FullSwingClip) -> URL {
    clip.folder.appending(path: version(for: clip) + ".json")
  }

  #if os(iOS)
    func matches(_ clip: FullSwingClip) -> Bool {
      if let live3D {
        return clip.id == clipID && model == LiveBall3D.version && live3D.model == model
          && live3D.position == .behind && live3D.shotID == clip.id && clip.foam == nil
      }
      return model == Self.version(for: clip)
    }

    static func nativeURL(_ clip: FullSwingClip) -> URL {
      clip.folder.appending(path: LiveBall3D.version + ".json")
    }
  #endif

  static func savedURL(_ clip: FullSwingClip) -> URL {
    // Keep archived estimates readable. Never rewrite the old sidecar.
    #if os(iOS)
      let native = nativeURL(clip)
      if FileManager.default.fileExists(atPath: native.path) { return native }
    #endif
    return archived(clip)?.0 ?? url(clip)
  }

  static func saved(_ clip: FullSwingClip) -> Self? {
    archived(clip)?.1
  }

  private static func archived(_ clip: FullSwingClip) -> (URL, Self)? {
    #if os(iOS)
      let native = nativeURL(clip)
      if FileManager.default.fileExists(atPath: native.path) {
        // Corruption or a mismatched measurement must not silently select
        // an earlier regressor from the same clip folder.
        guard let bytes = try? Data(contentsOf: native),
          let reading = try? JSONDecoder().decode(Self.self, from: bytes),
          let live = reading.live3D, reading.matches(clip),
          let clock = clip.clock, clock.seconds.indices.contains(reading.frame),
          abs(clock.seconds[reading.frame] - live.event) < 0.0001
        else { return nil }
        let expected = live.launch.map { [$0.mph, $0.elevation, $0.direction] } ?? []
        guard reading.values.count == expected.count,
          zip(reading.values, expected).allSatisfy({ abs($0 - $1) < 1e-7 }) else { return nil }
        return (native, reading)
      }
    #endif
    var files = [url(clip)]
    if version(for: clip) == version {
      files += (2...6).reversed().map { clip.folder.appending(path: "trail-arm-v\($0).json") }
    } else if version(for: clip) == launchVersion {
      files.append(clip.folder.appending(path: "trail-arm-ball-v2.json"))
      files.append(clip.folder.appending(path: "trail-arm-ball-v1.json"))
    }
    for source in files {
      guard let data = try? Data(contentsOf: source),
        let r = try? JSONDecoder().decode(Self.self, from: data),
        r.clipID == clip.id, r.model == source.deletingPathExtension().lastPathComponent,
        (clip.foam != nil) == (r.foam != nil),
        r.values.count == (r.foam == nil && !r.launchOnly ? 12 : 3),
        !r.launchOnly || (r.flight == nil && r.optical == nil && r.historyV1 == nil
          && r.values.allSatisfy(\.isFinite) && r.values[0] > 0 && !r.track.isEmpty),
        clip.clock?.seconds.indices.contains(r.frame) == true,
        r.optical.map({ $0.count == 3 }) ?? true
      else { continue }
      return (source, r)
    }
    return nil
  }

  // Supply the same still-air calibration to native review and gameplay.
  // Keep the measured launch and estimated spin independent of flight settings.
  static func project(_ values: [Double]) throws -> RegulationProjection? {
    guard values.count == 12, values.allSatisfy(\.isFinite), values[1] > 0, values[1] < 90,
      abs(values[2]) < 90, values[0] > 0, values[0] <= 300, (0...30000).contains(values[10])
    else { return nil }
    let coefficients = try flightCoefficients()
    return RegulationFlight.flight(
      .init(
        mph: values[0], elevation: values[1], direction: values[2], rpm: values[10],
        axis: values[11]),
      optical: false, coefficients: coefficients)
  }

  static func flightCoefficients() throws -> [Double] {
    let data = try Data(contentsOf: directory.appending(path: "Flight.json"))
    let profile = try JSONDecoder().decode([String: Double].self, from: data)
    guard let drag = profile["drag"], let lift = profile["lift"],
      (75...125).contains(drag), (75...125).contains(lift)
    else { throw Issue("Portrait flight calibration is missing.") }
    var coefficients = RegulationFlight.defaults
    for i in 0...2 { coefficients[i] *= drag / 100 }
    coefficients[3] *= lift / 100
    return coefficients
  }

  static func searchFrames(times: [Double], at hint: Double, coverSeconds: Double?) -> Set<Int> {
    // Discard malformed or stale metadata. No current trigger can retain
    // a local cover beyond 350 ms. A nil value is an ordinary point hint.
    let cover = coverSeconds.flatMap { (0...0.35).contains($0) ? $0 : nil } ?? 0
    return Set(times.indices.filter { i in
      let dt = times[i] - hint
      return dt > -cover - 0.05 && dt < 0.05
    })
  }

  // A long cover can begin with a fast strike. Search only the first two
  // frames on either side of its onset. The ordinary departure check still
  // rejects a club crossing a ball that immediately returns to view.
  static func reviewDeparture(
    _ patches: [PortraitMovie.Patch], times: [Double], hint: Double?, cover: Double?
  ) -> (frame: Int, onset: Double)? {
    guard let hint, let cover, cover > 0.040, cover <= 0.35, times.count == patches.count,
      let first = times.first, let last = times.last, hint <= last, hint - cover >= first
    else { return nil }
    let onset = hint - cover
    let near = Set(times.indices.filter { abs(times[$0] - onset) * 240 <= 2 })
    guard let frame = PortraitMovie.departures(patches, near: near).first else { return nil }
    return (frame, onset)
  }

  static func supportsReviewTrack(
    contact: PortraitContact?, frameTime: Double, onset: Double, elevation: Double
  ) -> Bool {
    // Require a fourth observation to check the fit independently of
    // the three points needed to solve it. This track cannot score.
    guard let contact, contact.ball.observations >= 4, elevation > 0, elevation < 90,
      onset.isFinite, abs(contact.ball.seconds - onset) * 240 <= 1.5 else { return false }
    return !contact.needsReview(at: frameTime, hint: onset)
  }

  private struct Proposal {
    let frame: Int
    let address: [Double]
    let rows: [[[Double]]]
  }

  private static func flightCenter(
    clip: FullSwingClip, geometry: PortraitGeometry, detector: PortraitDetector,
    times: [Double], nearby: Set<Int>
  ) async throws -> Proposal? {
    guard let first = nearby.min(), let last = nearby.max() else { return nil }
    // Include the complete 6-before / 9-after burst even for an onset
    // at the edge of the search. The extra frames cannot become centers.
    let span = max(0, first - 6)..<min(last + 10, times.count)
    guard (16...128).contains(span.count) else { return nil }
    let images = try await PortraitMovie.readFrames(
      clip: clip, origin: geometry.offset, burst: span, color: false)
    let rows = try detector.searchCandidates(images.luma)
    let distance = lensDistance(geometry)
    let diameter = 0.04267 * geometry.focal / distance
    // The ball moves away from this camera. A much larger bright region
    // crossing address is a poor candidate, even if it lasts many frames.
    let outgoing = rows.map { $0.filter { $0.count >= 4 && $0[2] <= diameter * 1.3 } }
    let seconds = Array(times[span])
    guard let reference = confirmedAddress(rows, near: SIMD2<Double>(geometry.address)),
      let track = PortraitSolver.outwardTrack(
        frames: images.luma, candidates: outgoing, address: SIMD2<Double>(reference),
        diameter: diameter),
      let fit = PortraitContact.flight(
        track: track, times: seconds, address: Pixel(reference[0], reference[1]),
        diameter: diameter, offset: geometry.offset[0], scan: geometry.scan, range: distance),
      let center = seconds.indices.min(by: {
        abs(seconds[$0] - fit.seconds) < abs(seconds[$1] - fit.seconds)
      }), nearby.contains(span.lowerBound + center), center >= 6, center + 9 < rows.count
    else { return nil }
    // Keep the observations measured against the unobscured reference.
    // The first image of a new 16-frame burst may already be a club.
    return Proposal(
      frame: span.lowerBound + center, address: reference, rows: Array(outgoing[(center - 6)...(center + 9)]))
  }

  // Use the same first observation and geometry as the v7 contact fit.
  // Report a mismatch, without assuming the source of the scale error.
  func ballSizeMismatch(_ clip: FullSwingClip) -> Bool {
    guard timingUncertain == true, contact == nil, !manual, clipID == clip.id,
      model == Self.version, clip.foam == nil, track.count >= 3,
      let first = track.first, first.count >= 5, first.prefix(5).allSatisfy(\.isFinite),
      first[3] > 0, let geometry = try? PortraitGeometry(clip)
    else { return false }
    let diameter = 0.04267 * geometry.focal / Self.lensDistance(geometry)
    return (2...60).contains(diameter) && !PortraitContact.diameterRatio.contains(first[3] / diameter)
  }

  // Recheck only automatic, marked-zone regulation clips that failed the
  // size check. A correction cannot turn a review-only event into a shot.
  func canRecheckScale(_ clip: FullSwingClip) -> Bool {
    guard let auto = clip.automatic, auto.detectedAt != nil, auto.reviewOnly != true,
      (auto.coverSeconds ?? 0) <= 0.040, auto.zone?.targetLine != nil, auto.ballRaw != nil, clip.continuous == nil,
      clip.impactPosition == nil, flight == nil, clip.clock?.seconds.indices.contains(frame) == true
    else { return false }
    return ballSizeMismatch(clip)
  }

  func reviewCopy(_ clip: FullSwingClip, lensMeters: Double, teeMM: Int) throws -> FullSwingClip {
    guard canRecheckScale(clip), var auto = clip.automatic, let ball = auto.ballRaw,
      (0.98 * 0.3048...5.25 * 0.3048).contains(lensMeters), PortraitGeometry.teeRange.contains(teeMM)
    else { throw Issue("Check the camera height and tee clearance for this recording.") }
    let lensCM = Int((100 * lensMeters).rounded())
    guard lensCM != clip.lensCM || teeMM != clip.teeMM else {
      throw Issue("These measurements match the saved setup to the nearest centimetre and millimetre.")
    }
    let alignment = try PortraitGeometry.zoneAlignment(
      ballRaw: ball, up: V3(clip.upRaw), focal: clip.focalPixels / 2, lensCM: lensCM,
      teeMM: teeMM, targetLine: auto.zone?.targetLine)
    auto.estimatedTee = nil
    auto.lensReferenceMeters = lensMeters
    return FullSwingClip(id: clip.id, requestedAt: clip.requestedAt, club: clip.club, mount: clip.mount,
      capture: clip.capture, viewpoint: clip.viewpoint, lensCM: lensCM, teeMM: teeMM,
      alignment: alignment, focalPixels: clip.focalPixels, upRaw: clip.upRaw,
      configuredReadoutSeconds: clip.configuredReadoutSeconds, clock: clip.clock,
      automatic: auto, golferID: clip.golferID)
  }

  // Deliberately bypass the library's save path. The returned projection is
  // temporary and cannot replace an archived analysis or enter a round.
  func reviewProjection(_ clip: FullSwingClip, lensMeters: Double, teeMM: Int, rtx: Bool)
    async throws -> RegulationProjection?
  {
    let copy = try reviewCopy(clip, lensMeters: lensMeters, teeMM: teeMM)
    let reading = try await Self.analyze(copy, rtx: rtx)
    return reading.projection
  }

  private static func lensDistance(_ geometry: PortraitGeometry) -> Double {
    let z = geometry.eye[2] - 0.021335 - Double(geometry.teeMM) / 1000
    return hypot(hypot(geometry.eye[0], geometry.eye[1]), z)
  }

  static func confirmedAddress(_ rows: [[[Double]]], near origin: SIMD2<Double>) -> [Double]? {
    let rest = PortraitSolver.restingBall(rows, near: origin)
    return rest.stable ? [rest.center.x, rest.center.y] : nil
  }

  static func supportsRTX(_ clip: FullSwingClip) -> Bool {
    clip.capture.fps == 240 && clip.foam == nil && clip.viewpoint == .trailArm
      && clip.mount == .portrait && clip.impactPosition == nil
  }

  static func analyze(
    _ clip: FullSwingClip, at manual: Int? = nil, rtx: Bool = false
  ) async throws -> Self {
    #if os(iOS)
      if clip.foam == nil, clip.viewpoint == .trailArm, clip.mount == .portrait,
        clip.impactPosition == nil, !clip.capture.demo, clip.automatic?.detectedAt != nil {
        guard clip.capture.fps == 240 else { throw Issue("3D launch requires 240 fps. Video saved.") }
        return try await LiveBall3D.behind(clip, frame: manual)
      }
    #endif
    let geometry = try PortraitGeometry(clip)
    guard available else { throw Issue("Portrait weights are absent from this build.") }
    guard let times = clip.clock?.seconds else { throw Issue("Missing movie clock.") }
    if rtx, supportsRTX(clip), Assets.rtxNativeDirectory != nil {
      // A timing-review result is final. Only a failed detection or load may
      // retry on the original models, with a fresh proposal and track.
      if let reading = try? await attempt(
        clip, at: manual, geometry: geometry, times: times, detector: PortraitDetector(rtx: true))
      {
        #if os(iOS)
          var result = reading
          result.rtxDetector = true
          if manual == nil, reading.projection != nil || reading.hasLaunchFit,
            let ball = clip.automatic?.ballRaw,
            times.indices.contains(reading.frame), !clip.mountChanged, !clip.interrupted,
            clip.automatic?.reviewOnly != true
          {
            result.rtx = await RTXInference.shared.movie(clip.movie, view: "behind",
              anchor: ball, impact: reading.contact?.seconds ?? times[reading.frame], club: clip.club,
              teeMM: Double(clip.teeMM ?? 0))
          }
          return result
        #else
          return reading
        #endif
      }
      try Task.checkCancellation()
    }
    return try await attempt(
      clip, at: manual, geometry: geometry, times: times, detector: PortraitDetector())
  }

  private static func attempt(
    _ clip: FullSwingClip, at manual: Int?, geometry: PortraitGeometry, times: [Double],
    detector: PortraitDetector
  ) async throws -> Self {
    let launchOnly = version(for: clip) == launchVersion
    let locked = clip.foam == nil && clip.automatic?.ballRaw != nil
      && clip.automatic?.detectedAt != nil && manual == nil
    let prolonged = locked && (clip.automatic?.coverSeconds ?? 0) > 0.040
    var proposal: Proposal?
    var reviewOnset: Double?
    var centers: [Int]
    if let manual {
      centers = [manual]
    } else {
      let start = (0..<2).map { geometry.offset[$0] + Int(geometry.address[$0].rounded()) - 6 }
      let patches = try await PortraitMovie.readFrames(
        clip: clip, origin: start, color: clip.foam != nil)
      let nearby = clip.automatic?.offsetSeconds.map { hint in
        searchFrames(times: times, at: hint, coverSeconds: locked ? clip.automatic?.coverSeconds : nil)
      }
      centers = PortraitMovie.departures(
        patches.luma, cb: patches.cb, cr: patches.cr, near: locked ? nearby : nil)
      // This extra pass can fail on a truncated movie. Keep the original
      // patch candidates and validate the chosen burst against its own clock.
      if locked, let nearby, let candidate = try? await flightCenter(
        clip: clip, geometry: geometry, detector: detector, times: times, nearby: nearby),
        prolonged || (centers.first.map({ abs($0 - candidate.frame) > 1 }) ?? true)
      {
        proposal = candidate
        centers = [candidate.frame] + centers.filter { $0 != candidate.frame }.prefix(2)
      }
      if prolonged {
        // Preserve the original detector order and its outward-flight
        // proposal. Only the final native pass may try one extra burst.
        centers = proposal.map { [$0.frame] } ?? []
        if !detector.usesRTX, clip.capture.fps == 240, !clip.interrupted, !clip.mountChanged,
          clip.automatic?.reviewOnly != true,
          let retry = reviewDeparture(patches.luma, times: times, hint: clip.automatic?.offsetSeconds,
            cover: clip.automatic?.coverSeconds)
        {
          reviewOnset = retry.onset
          centers.append(retry.frame)
        }
      }
      try Task.checkCancellation()
      // Keep the original post-ranking filter on foam and older unlocked clips.
      if !locked, let nearby { centers = centers.filter(nearby.contains) }
    }
    var gap = false
    for (index, center) in centers.enumerated() {
      // The same timestamp may need a fresh 16-frame fit using the live
      // address when the wider search could not refine that address.
      let retryOnset = index == centers.count - 1 ? reviewOnset : nil
      guard let range = try? PortraitMovie.window(at: center, times: times, foam: clip.foam != nil)
      else {
        gap = true
        continue
      }
      let burst = try await PortraitMovie.readFrames(
        clip: clip, origin: geometry.offset, burst: range, color: clip.foam != nil,
        club: clip.foam == nil && !launchOnly && PortraitClubHead.bundled != nil)
      if clip.foam != nil {
        let setup = try geometry.foamSetup(clip)
        let pose = try setup.solve()
        let diameter = 2 * setup.ballRadius * setup.focal / pose.center.z
        // Use one consistent image representation for a whole path. Both
        // passes must independently satisfy the same timing and fit checks.
        let contrast = burst.foamContrast(address: geometry.address, diameter: diameter)
        for frames in [contrast, burst.luma].compactMap({ $0 }) {
          let mark = try detector.setup(frames[0], x: geometry.address[0], y: geometry.address[1])
          let address = mark.map { Array($0.prefix(2)) } ?? geometry.address
          let rows = try detector.candidates(frames)
          guard
            let track = PortraitSolver.ballTrack(
              frames: frames, candidates: rows, address: address, diameter: diameter,
              times: times[range])
          else { continue }
          let detections = try geometry.foamDetections(track, times: times[range])
          guard var launch = Estimator.stableFoamFit(detections, setup),
            abs(launch.impactSeconds - times[center]) <= 2.0 / 240
          else { continue }
          // Match the club and launch origins to the resting ball used by
          // the tracker. Keep the trigger calibration for subpixel jitter.
          var calibration = setup
          let rest = PortraitSolver.restingBall(rows, near: SIMD2<Double>(address))
          let ball = Pixel(
            Double(geometry.offset[1]) + rest.center.y,
            539 - Double(geometry.offset[0]) - rest.center.x)
          let shift = ball.distance(setup.ball)
          if rest.stable, shift > 2, shift <= diameter / 2,
            let corrected = try? geometry.foamSetup(clip, refinedBall: ball),
            let fit = Estimator.stableFoamFit(detections, corrected),
            abs(fit.impactSeconds - times[center]) <= 2.0 / 240,
            fit.medianPixelError < launch.medianPixelError
          {
            calibration = corrected
            launch = fit
          }
          let analysis = Analysis(
            times: Array(times[range]), track: detections, launch: launch, status: "Foam launch")
          let foam = await ClubLab.projectFoam(
            analysis, url: clip.movie, setup: calibration, club: clip.club, fps: clip.capture.fps)
          return Self(
            clipID: clip.id, model: foamVersion, frame: center, manual: manual != nil,
            addressRefined: calibration.ball != setup.ball,
            values: [launch.mph, launch.elevation, launch.direction],
            track: track, optical: nil, flight: nil, foam: foam,
            refinedFoamBall: calibration.ball == setup.ball ? nil : calibration.ball)
        }
        continue
      }
      let frames = burst.luma
      let recovered = retryOnset == nil && proposal?.frame == center ? proposal : nil
      let rows = try recovered?.rows ?? detector.candidates(frames)
      // The first burst image can already show the head instead of the
      // ball. Preserve the live lock unless multiple sightings agree.
      let mark: [Double]?
      if locked {
        mark = recovered?.address ?? confirmedAddress(rows, near: SIMD2<Double>(geometry.address))
      } else {
        mark = try detector.setup(frames[0], x: geometry.address[0], y: geometry.address[1])
      }
      let address = mark.map { Array($0.prefix(2)) } ?? geometry.address
      guard
        let result = try PortraitSolver.solve(
          frames: frames, candidates: rows, address: address, eye: geometry.eye,
          matrix: geometry.matrix, focal: geometry.focal, offset: geometry.offset,
          scan: geometry.scan, exposure: clip.capture.exposure, club: geometry.club,
          teeMM: geometry.teeMM, launchOnly: launchOnly, locked: locked, recovered: recovered != nil)
      else { continue }
      if recovered != nil && !(result.values[1] > 0 && result.values[1] < 90) { continue }
      let distance = lensDistance(geometry)
      let diameter = 0.04267 * geometry.focal / distance
      let markPixel = Pixel(geometry.address[0], geometry.address[1])
      let detected = try? PortraitClubHead.bundled?.approach(
        frames: burst.club, address: markPixel, diameter: diameter)
      let approach = detected ?? PortraitClubTrace.approach(
        frames: frames, address: markPixel, diameter: diameter)
      var contact: PortraitContact?
      let hint = clip.automatic?.offsetSeconds
      if locked {
        // Refit the actual winning burst, not the earlier search proposal.
        let burstTimes = Array(times[range])
        let rest = Pixel(address[0], address[1])
        if let fit = PortraitContact.flight(
          track: result.track, times: burstTimes, address: rest, diameter: diameter,
          offset: geometry.offset[0], scan: geometry.scan, range: distance)
        {
          let club = approach.flatMap {
            PortraitContact.approach(
              $0, times: burstTimes, address: rest, diameter: diameter,
              offset: geometry.offset[0], scan: geometry.scan)
          }
          contact = PortraitContact.combine(fit, club: club, hint: hint,
            soundDelta: clip.automatic?.soundDeltaSeconds, range: distance)
        }
      }
      if let onset = retryOnset {
        guard supportsReviewTrack(contact: contact, frameTime: times[center], onset: onset,
          elevation: result.values[1]) else { continue }
      }
      if locked && (requiresTimingReview(hint: hint, frameTime: times[center], prolonged: prolonged)
        || contact?.needsReview(at: times[center], hint: hint) != false)
      {
        return Self(
          clipID: clip.id, model: version(for: clip), frame: center, manual: false,
          addressRefined: mark != nil, values: result.values, track: result.track,
          optical: nil, flight: nil, clubApproach: approach, centersOnly: result.centersOnly,
          timingUncertain: true, contact: contact)
      }
      if launchOnly {
        return Self(clipID: clip.id, model: launchVersion, frame: center, manual: manual != nil,
          addressRefined: mark != nil, values: result.values, track: result.track,
          optical: nil, flight: nil, centersOnly: result.centersOnly, contact: contact)
      }
      // Optical rotation is supplemental. A no-read never changes contact spin.
      let optical = try? PortraitOptical.estimate(
        frames: frames, track: result.track, launch: Array(result.values.prefix(3)),
        scan: geometry.scan)
      return Self(
        clipID: clip.id, model: version, frame: center, manual: manual != nil,
        addressRefined: mark != nil, values: result.values, track: result.track,
        optical: optical, flight: try project(result.values), clubFromLaunch: result.clubFromLaunch,
        clubApproach: approach, fitErrorPixels: result.station[16],
        ballPixelErrors: result.pixelErrors, visibleClubFrames: result.visibleClubFrames,
        centersOnly: result.centersOnly, historyV1: PortraitSolver.comparison(result.station),
        contact: contact)
    }
    if gap { throw Issue("Missing or irregular frames near impact. Check the selected frame.") }
    if clip.foam != nil {
      throw Issue("No stable foam flight. Check the profile, lighting and visible ball travel.")
    }
    throw Issue("No clear flight in Regulation. For a foam ball, start a new session in Foam.")
  }
}

@MainActor final class PortraitLibrary: ObservableObject {
  static let shared = PortraitLibrary()
  @Published private(set) var running = Set<UUID>()
  @Published private(set) var errors = [UUID: String]()
  @Published private(set) var results = [UUID: PortraitAnalysis]()

  func load(_ clip: FullSwingClip) {
    if results[clip.id] == nil { results[clip.id] = PortraitAnalysis.saved(clip) }
  }

  func run(
    _ clip: FullSwingClip, frame: Int? = nil, rtx: Bool = false, practice: Bool = false,
    completion: ((Result<PortraitAnalysis, Error>) -> Void)? = nil
  ) {
    guard clip.viewpoint == .trailArm, running.insert(clip.id).inserted else { return }
    errors[clip.id] = nil
    #if os(iOS)
      // Keep the selected camera path stable across the asynchronous fit.
      let strikePack = frame == nil && BehindStrike.applies(to: clip) ? RTXPack.temporalDirectory : nil
    #endif
    Task {
      defer { running.remove(clip.id) }
      do {
        let result = try await Task.detached(priority: .utility) {
          var result = try await PortraitAnalysis.analyze(clip, at: frame, rtx: rtx)
          #if os(iOS)
            if let pack = strikePack {
              result.strike = await BehindStrike.check(clip, fit: result, directory: pack)
            }
            if practice { result.freezePracticeFlight(clip) }
          #endif
          #if os(iOS)
            let path = result.live3D != nil ? PortraitAnalysis.nativeURL(clip) : PortraitAnalysis.url(clip)
          #else
            let path = PortraitAnalysis.url(clip)
          #endif
          try JSONEncoder().encode(result).write(to: path, options: .atomic)
          return result
        }.value
        results[clip.id] = result
        #if os(iOS)
          SwingArchive.shared.enqueue(.clip(clip))
        #endif
        completion?(.success(result))
      } catch {
        errors[clip.id] = error.localizedDescription
        #if os(iOS)
          // A trigger can still locate the body window after a ball no-read.
          if clip.automatic?.offsetSeconds != nil { SwingArchive.shared.enqueue(.clip(clip)) }
        #endif
        completion?(.failure(error))
      }
    }
  }
}
