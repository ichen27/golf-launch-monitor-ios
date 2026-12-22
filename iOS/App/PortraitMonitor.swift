import AVFoundation
import Foundation
import simd

/// Keep the last known setting as a fallback when the silhouette is unclear.
/// A stable per-ball estimate takes precedence for both projection and storage.
struct PortraitClubSelection: Equatable {
  let name: String
  let teeMM: Int

  init(_ name: String, teeMM: Int? = nil) {
    self.name = name
    self.teeMM = teeMM ?? (name == "Driver" ? 35 : 0)
  }

  var position: String { teeMM == 0 ? "No tee" : "\(teeMM) mm tee" }

  var launchOnly: Bool { PortraitGeometry.clubKey(name) == nil }

  func problem(foam: Bool) -> String? {
    if foam && launchOnly { return "Choose a supported foam club or use Capture only." }
    return problem
  }

  var problem: String? {
    guard !name.isEmpty, ClubBag.valid(name) else { return "Choose a club from the bag." }
    guard PortraitGeometry.teeRange.contains(teeMM) else {
      return "Enter a tee height of 0–\(PortraitGeometry.teeRange.upperBound) mm. Use 0 for a ball on the mat."
    }
    return nil
  }
}

/// Called exclusively on the camera's sample queue, except for setClub and keepRecent.
/// The camera rolls continuously while any earlier movie is being analyzed.
final class PortraitMonitor {
  enum Event {
    case searching, armed, lowContrast, checking
    case located(Pixel)
    case clearance(PortraitHeightSamples.Status)
    case departure(UUID)
    case review(UUID)
    case saved(FullSwingClip)
    case kept(Result<FullSwingClip, Error>)
    case failed(UUID, String)
    case stopped(String)
  }

  private let setup: FullSwingClip
  private var scanUp: V3?
  private var stereo: StereoCalibration?
  private let session: UUID
  private let zone: PortraitZone?
  private let emit: (Event) -> Void
  private let trigger: PortraitTrigger
  #if os(iOS)
    private let temporal: RTXLiveCue?
  #endif
  private let buffer: PortraitBuffer
  private let lock = NSLock()
  private var requestedClub: PortraitClubSelection
  private var resetRequested = false
  private var checkingClub = false
  private var keepRequested: PortraitClubSelection?
  private var selected: PortraitClubSelection
  private let lensReference: Double?
  private var heightSamples = PortraitHeightSamples()
  private var lockID = 0
  private var recheckDelay = 0
  private var guidanceDeadline: Double?
  private var heightAnchor: Pixel?
  private var measuredTee: Int? { heightSamples.status.teeMM }

  // Capture the lock identity on the sample queue. The contour fit runs
  // on the throttled preview queue, never in the 240 fps trigger path.
  func heightProbe(up: V3) -> ((CGImage) -> Double?, Int)? {
    guard !stopped, let point = heightAnchor,
      zone != nil, lensReference != nil, pending == nil else { return nil }
    // Recheck an accepted tee at half the preview rate. Keep the actual
    // contour fit off the sensor queue and freeze it during a departure.
    if measuredTee != nil {
      guard setup.foam == nil else { return nil }
      if recheckDelay > 0 {
        recheckDelay -= 1
        return nil
      }
      recheckDelay = 1
    }
    let focal = setup.focalPixels / 2
    let foam = setup.foam
    return ({ BallSilhouette.portraitDrop($0, at: point, up: up, focal: focal, foam: foam) }, lockID)
  }

  func acceptDrop(_ drop: Double?, lockID id: Int) {
    guard !stopped, id == lockID, heightAnchor != nil, pending == nil,
      let lensReference else { return }
    let previous = heightSamples.status
    heightSamples.observe(lens: lensReference, drop: drop)
    if previous != heightSamples.status {
      guidanceDeadline = nil
      emit(.clearance(heightSamples.status))
    }
  }

  private func resetHeight(_ point: Pixel? = nil) {
    lockID += 1
    recheckDelay = 0
    heightAnchor = point
    if heightSamples.status != .assumed || guidanceDeadline != nil { emit(.clearance(.assumed)) }
    guidanceDeadline = nil
    heightSamples = PortraitHeightSamples()
  }
  private var stopped = false
  private var sequence: Int
  private var firstTime: Double?
  private var displayed = PortraitTrigger.State.searching
  private struct Pending {
    let time: Double
    let ball: Pixel
    let up: V3
    let info: CaptureInfo
    let date: Date
  }
  private var pending: Pending?
  private var lastFrame: Double?
  private var lastImpact = -Double.infinity
  private var lastReview = -Double.infinity
  var sound: ImpactSound?
  private var peaks = [Double]()

  // Only camera-clock peak times enter this bounded history. Sound alone
  // can neither trigger a recording nor establish a ball departure.
  func observeSound(_ seconds: Double) {
    guard !stopped, seconds.isFinite else { return }
    peaks.append(seconds)
    if peaks.count > 4 { peaks.removeFirst() }
  }

  static func soundDelta(_ peaks: [Double], hint: Double, cover: Double) -> Double? {
    guard hint.isFinite, (0...0.35).contains(cover) else { return nil }
    let near = peaks.map { $0 - hint }.filter { (-cover - 0.025...0.040).contains($0) }
    return near.count == 1 ? near.first : nil
  }

  init(
    setup: FullSwingClip, session: UUID, sequence: Int, ballOnly: Pixel? = nil,
    zone: PortraitZone? = nil, lensReference: Double? = nil,
    emit: @escaping (Event) -> Void
  ) throws {
    guard setup.viewpoint == .trailArm, setup.upRaw.count == 3,
      setup.mount == .portrait,
      setup.capture.fps == 240, setup.capture.width == 1920, setup.capture.height == 1080
    else { throw Issue("For Auto, use 1080p at 240 fps with the phone upright.") }
    self.setup = setup
    if !setup.capture.demo, let mount = setup.capture.stereo, mount.position == .behind {
      stereo = mount
    }
    if let scan = setup.capture.groundScan, let x = scan["scanUpX"],
      let y = scan["scanUpY"], let z = scan["scanUpZ"] {
      scanUp = V3(x, y, z)
    }
    self.lensReference = lensReference
    self.session = session
    self.sequence = sequence
    let initial = PortraitClubSelection(setup.club, teeMM: setup.teeMM)
    self.selected = initial
    self.requestedClub = initial
    self.emit = emit
    self.zone = zone
    #if os(iOS)
      self.temporal = setup.foam == nil ? RTXPack.temporalDirectory.flatMap { directory in
        try? RTXLiveCue(model: RTXTrigger(directory: directory, view: "behind"))
      } : nil
    #endif
    if let zone {
      guard zone.valid else { throw Issue("Redraw the hitting zone.") }
      if let line = zone.targetLine {
        guard setup.upRaw.count == 3, let height = setup.lensCM else {
          throw Issue("Check the phone position and lens height.")
        }
        _ = try PortraitGeometry.zoneForward(
          line, up: V3(setup.upRaw), focal: setup.focalPixels / 2, lensCM: height)
      }
      trigger = try PortraitTrigger(zone: zone, foam: setup.foam != nil)
    } else if let mark = setup.alignment?.ballRaw ?? ballOnly {
      trigger = try PortraitTrigger(ballRaw: mark, foam: setup.foam != nil)
    } else {
      throw Issue("Select the hitting zone.")
    }
    buffer = try PortraitBuffer(fps: setup.capture.fps) { message in emit(.stopped(message)) }
  }

  @discardableResult
  func setClub(_ selection: PortraitClubSelection) -> Bool {
    lock.withLock {
      guard !stopped, !checkingClub else { return false }
      requestedClub = selection
      resetRequested = true
      return true
    }
  }

  // Apply changes at a frame boundary on the sample queue. Require a fresh
  // resting-ball lock before accepting a departure with the new club.
  func observeBall(_ pixel: CVPixelBuffer, at time: Double) -> PortraitTrigger.State {
    if let change = lock.withLock({
      defer { resetRequested = false }
      return resetRequested ? requestedClub : nil
    }) {
      flushPending()
      peaks.removeAll()
      resetHeight()
      selected = change
      trigger.reset()
    }
    guard !selected.name.isEmpty else { return .searching }
    let state = trigger.observe(pixel, at: time)
    // Publish the swing lock before scheduling any UI callbacks. If a tap
    // won the race with detection, discard this old frame and reset next.
    let checking = (state == .armed && trigger.checkingDeparture) || trigger.gapBall != nil
    guard lock.withLock({
      guard !resetRequested else { return false }
      checkingClub = checking || state == .checking
      return true
    }) else { return .searching }
    #if os(iOS)
      if let temporal, let ball = trigger.center {
        temporal.observe(at: time, x: ball.x, y: ball.y) {
          RTXCrop.rgb(pixel, anchor: ball, view: "behind")
        }
      } else {
        temporal?.reset()
      }
    #endif
    // A regulation ball stays locked while the club crosses it. Freeze
    // the tee and the current game watch at the first obscured frame.
    if checking { return .checking }
    if trigger.coverExpired { flushPending() }
    if state == .armed, let center = trigger.center {
      if heightAnchor.map({ $0.distance(center) > 1 }) ?? true {
        resetHeight(center)
        // Give the first three preview observations time to arrive before
        // announcing Ready. An unreadable contour must never stall capture.
        if setup.foam == nil, zone != nil, lensReference != nil {
          guidanceDeadline = time + 0.45
          emit(.clearance(.sampling))
        }
      } else if let deadline = guidanceDeadline, time >= deadline {
        guidanceDeadline = nil
        emit(.clearance(.assumed))
      }
    } else if state == .searching || state == .lowContrast {
      if heightAnchor != nil { resetHeight() }
    }
    return state
  }

  // The UI requests a copy. Only the camera queue touches the ring or
  // allocates a sequence number. Neither the lock nor the trigger is reset.
  func keepRecent() {
    let accepted = lock.withLock {
      guard !stopped else { return false }
      // The camera may still be processing the previous club. Use the
      // label visible at the tap, even if it changes before the next frame.
      keepRequested = requestedClub
      return true
    }
    if !accepted { emit(.kept(.failure(Issue("Recording has stopped.")))) }
  }

  private func copyIfRequested(up: V3, info: @autoclosure () -> CaptureInfo?) {
    guard let club = lock.withLock({
      defer { keepRequested = nil }
      return keepRequested
    }) else { return }
    let clip = makeClip(ball: nil, up: up, info: info() ?? setup.capture, date: Date(), keptClub: club)
    store(clip, impact: nil)
  }

  func stop() {
    guard !stopped else { return }
    lock.withLock { stopped = true }
    sound?.stop()
    sound = nil
    copyIfRequested(up: V3(setup.upRaw), info: setup.capture)
    flushPending()
    buffer.stop()
  }

  // A pause or a clock gap can interrupt a long occlusion. Keep the video
  // for review without making a claim about the missing frames.
  private func flushPending() {
    guard let candidate = pending else { return }
    pending = nil
    save(candidate, reviewOnly: true)
  }

  func observe(
    _ sample: CMSampleBuffer, pixel: CVPixelBuffer, up: V3, info: @autoclosure () -> CaptureInfo?
  ) {
    guard !stopped else { return }
    if stereo?.heightMeters != nil {
      stereo?.observe(up: up)
      if stereo?.heightMeters == nil {
        stop()
        emit(.stopped("Camera setup expired. Check the stand and calibrate again."))
        return
      }
    }
    // A free zone can keep running through a tilt change. Retire its scan
    // even if the phone returns to the original angle before the next shot.
    if let scanUp, simd_dot(scanUp, simd_normalize(up)) < cos(2.0 * .pi / 180) {
      self.scanUp = nil
    }
    guard FullSwingMount(up: up) == .portrait, setup.upRaw.count == 3,
      (zone != nil && zone?.targetLine == nil && zone?.footprint == nil)
        || simd_distance(up, V3(setup.upRaw)) < 0.035
    else {
      stop()
      emit(.stopped("Phone moved. Stand it upright and check the hitting area."))
      return
    }
    let time = sample.presentationTimeStamp.seconds
    buffer.append(sample)
    copyIfRequested(up: up, info: info())
    if firstTime == nil { firstTime = time }
    if let lastFrame, time - lastFrame > trigger.maximumFrameGap {
      flushPending()
      peaks.removeAll()
    }
    lastFrame = time
    // Keep encoding every frame, but defer the next full-zone search until
    // the launch burst (nine post-impact frames at 240 fps) has cleared.
    guard time - lastImpact >= 0.060 else { return }
    let state = observeBall(pixel, at: time)
    if state == .checking, pending == nil, let ball = trigger.center ?? trigger.gapBall,
      let now = info()
    {
      pending = Pending(time: time, ball: ball, up: up, info: now, date: Date())
    }
    if state == .departed, let ball = trigger.center, let now = pending?.info ?? info() {
      // The physical trigger must independently see the ball leave without
      // returning. Only the hint used to search the saved movie can move.
      let optical = trigger.impactTime ?? time
      #if os(iOS)
        let impact = temporal?.confirmedHint(departure: optical, cover: trigger.coverDuration)
          ?? optical
      #else
        let impact = optical
      #endif
      let origin = pending?.time ?? time
      let date = (pending?.date ?? Date()).addingTimeInterval(impact - origin)
      save(
        Pending(time: impact, ball: ball, up: pending?.up ?? up, info: now, date: date),
        cover: trigger.coverDuration)
      resetHeight()
    }
    // A verified return or a stable replacement cancels the tentative
    // save. Only a timed-out or interrupted cover needs a review clip.
    if state != .checking { pending = nil }
    let warming = time - (firstTime ?? time) < 2
    let next: PortraitTrigger.State =
      state == .departed || (state == .armed && warming)
      ? .searching : state
    if next != displayed {
      displayed = next
      switch next {
      case .armed:
        if let point = trigger.center { emit(.located(point)) }
        emit(.armed)
      case .checking: emit(.checking)
      case .lowContrast: emit(.lowContrast)
      case .searching, .departed: emit(.searching)
      }
    }
  }

  private func save(_ candidate: Pending, reviewOnly: Bool = false, cover: Double = 0) {
    let impact = candidate.time
    guard impact - lastImpact > 0.6, zone?.contains(candidate.ball) != false else { return }
    if reviewOnly {
      // An uncertain event within the previous review's follow-through
      // already has video. It must never suppress a subsequent departure.
      guard impact - lastReview > 1.3 else { return }
      lastReview = impact
    } else {
      lastImpact = impact
    }
    let date = candidate.date
    var take = makeClip(ball: candidate.ball, up: candidate.up, info: candidate.info, date: date)
    if cover > 0 { take.automatic?.coverSeconds = cover }
    if !reviewOnly && setup.foam == nil {
      if !take.capture.demo { take.automatic?.observedDeparture = true }
      take.automatic?.soundDeltaSeconds = Self.soundDelta(peaks, hint: impact, cover: cover)
    }
    peaks.removeAll()
    if reviewOnly { take.automatic?.reviewOnly = true }
    emit(reviewOnly ? .review(take.id) : .departure(take.id))
    store(take, impact: impact)
  }

  private func store(_ clip: FullSwingClip, impact: Double?) {
    buffer.store(clip, impact: impact) { [emit] result in
      if impact == nil { emit(.kept(result)); return }
      switch result {
      case .success(let saved): emit(.saved(saved))
      case .failure(let error): emit(.failed(clip.id, error.localizedDescription))
      }
    }
  }

  func makeClip(
    ball: Pixel?, up: V3, info: CaptureInfo, date: Date, keptClub: PortraitClubSelection? = nil
  ) -> FullSwingClip {
    sequence += 1
    let equipment = ball == nil ? (keptClub ?? selected) : selected
    let estimate = ball == nil ? nil : measuredTee
    let tee = estimate ?? equipment.teeMM
    // Never use a preview anchor or a floor-line endpoint as the ball.
    let aligned: FullSwingAlignment?
    if let ball, zone != nil {
      aligned = try? PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: tee, targetLine: zone?.targetLine)
    } else if let ball {
      aligned = try? setup.alignment?.translatedBall(
        to: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: tee)
    } else {
      aligned = nil
    }
    // The camera supplies fresh exposure and format for every swing. Attach
    // setup geometry only if the capture-time pose still matches the scan.
    var info = info
    info.groundScan = info.demo || scanUp == nil ? nil : MatScanSnapshot.validatedFeatures(
      setup.capture.groundScan, position: .behind, up: up)
    info.stereo = info.demo ? nil : stereo?.snapshot(
      up: up, fps: info.fps, width: info.width, height: info.height)
    if let ball, let mount = info.stereo, let h = setup.lensCM {
      let heading = zone?.targetLine.flatMap {
        try? PortraitGeometry.zoneForward($0, up: up, focal: setup.focalPixels / 2, lensCM: h)
      }
      info.stereo = mount.withBall(pixel: ball, teeMeters: Double(tee) / 1000,
        radiusMeters: setup.foam.map { $0.diameterMM / 2000 } ?? radius, forward: heading)
    }
    let stale = setup.capture.stereo?.heightMeters != nil && info.stereo?.heightMeters == nil
    return FullSwingClip(
      id: UUID(), requestedAt: date, club: equipment.name, mount: .portrait,
      capture: info, viewpoint: .trailArm, lensCM: stale ? nil : setup.lensCM, teeMM: tee,
      alignment: stale ? nil : aligned, focalPixels: setup.focalPixels, upRaw: [up.x, up.y, up.z],
      configuredReadoutSeconds: setup.configuredReadoutSeconds,
      mountChanged: stale, automatic: .init(
        session: session, sequence: sequence, detectedAt: ball == nil ? nil : date,
        estimatedTee: ball == nil ? nil : estimate != nil, lensReferenceMeters: lensReference,
        reviewOnly: ball == nil ? true : nil, ballRaw: ball, zone: zone),
      foam: setup.foam, golferID: setup.golferID)
  }
}

#if targetEnvironment(simulator)
  extension PortraitMonitor {
    /// A simulator has no camera. Feed the same sample path using an explicitly
    /// provisioned synthetic take, without giving the detector an impact time.
    func replay(_ clip: FullSwingClip) async throws {
      guard clip.capture.camera == "Synthetic preview", clip.automatic == nil else {
        throw Issue("Expected a synthetic full swing.")
      }
      let asset = AVURLAsset(url: clip.movie)
      guard let track = try await asset.loadTracks(withMediaType: .video).first else {
        throw Issue("Missing test video.")
      }
      let reader = try AVAssetReader(asset: asset)
      let output = AVAssetReaderTrackOutput(
        track: track,
        outputSettings: [
          kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
        ])
      output.alwaysCopiesSampleData = false
      reader.add(output)
      guard reader.startReading() else { throw reader.error ?? Issue("Could not replay fixture.") }
      defer { stop() }
      let start = ContinuousClock.now
      while let sample = output.copyNextSampleBuffer() {
        try Task.checkCancellation()
        guard let pixel = sample.imageBuffer else { throw Issue("Missing test frame.") }
        try await Task.sleep(
          until: start + .seconds(sample.presentationTimeStamp.seconds),
          clock: .continuous)
        observe(sample, pixel: pixel, up: V3(clip.upRaw), info: clip.capture)
      }
      if let error = reader.error { throw error }
    }
  }
#endif
