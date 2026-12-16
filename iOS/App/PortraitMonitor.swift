import AVFoundation
import Foundation
import simd

/// Snapshot both settings at the same frame boundary. The default is a
/// suggestion only. Projection uses the height saved with the recording.
struct PortraitClubSelection: Equatable {
  let name: String
  let teeMM: Int

  init(_ name: String, teeMM: Int? = nil) {
    self.name = name
    self.teeMM = teeMM ?? (name == "Driver" ? 35 : 0)
  }

  var position: String { teeMM == 0 ? "No tee" : "\(teeMM) mm tee" }

  var problem: String? {
    guard PortraitGeometry.clubKey(name) != nil else {
      return "Choose a supported club for estimates or use Capture only."
    }
    guard PortraitGeometry.teeRange.contains(teeMM) else {
      return "Enter a tee height of 0–60 mm. Use 0 for a ball on the mat."
    }
    return nil
  }
}

/// Called exclusively on the camera's sample queue, except for setClub.
/// The camera rolls continuously while any earlier movie is being analyzed.
final class PortraitMonitor {
  enum Event {
    case searching, armed, lowContrast, checking
    case departure(UUID)
    case review(UUID)
    case saved(FullSwingClip)
    case failed(UUID, String)
    case stopped(String)
  }

  private let setup: FullSwingClip
  private let session: UUID
  private let zone: PortraitZone?
  private let emit: (Event) -> Void
  private let trigger: PortraitTrigger
  private let buffer: PortraitBuffer
  private let lock = NSLock()
  private var pendingClub: PortraitClubSelection?
  private var selected: PortraitClubSelection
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

  init(
    setup: FullSwingClip, session: UUID, sequence: Int, ballOnly: Pixel? = nil,
    zone: PortraitZone? = nil,
    emit: @escaping (Event) -> Void
  ) throws {
    guard setup.viewpoint == .trailArm,
      setup.mount == .portrait,
      setup.capture.fps == 240, setup.capture.width == 1920, setup.capture.height == 1080
    else { throw Issue("For Auto, use 1080p at 240 fps with the phone upright.") }
    self.setup = setup
    self.session = session
    self.sequence = sequence
    self.selected = PortraitClubSelection(setup.club, teeMM: setup.teeMM)
    self.emit = emit
    self.zone = zone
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

  func setClub(_ selection: PortraitClubSelection) {
    lock.withLock { pendingClub = selection }
  }

  // Apply changes at a frame boundary on the sample queue. Require a fresh
  // resting-ball lock before accepting a departure with the new club.
  func observeBall(_ pixel: CVPixelBuffer, at time: Double) -> PortraitTrigger.State {
    if let change = lock.withLock({
      defer { pendingClub = nil }
      return pendingClub
    }) {
      flushPending()
      selected = change
      trigger.reset()
    }
    return trigger.observe(pixel, at: time)
  }

  func stop() {
    guard !stopped else { return }
    stopped = true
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
    guard FullSwingMount(up: up) == .portrait, setup.upRaw.count == 3,
      (zone != nil && zone?.targetLine == nil) || simd_distance(up, V3(setup.upRaw)) < 0.035
    else {
      stop()
      emit(.stopped("Phone moved. Stand it upright and check the hitting area."))
      return
    }
    let time = sample.presentationTimeStamp.seconds
    buffer.append(sample)
    if firstTime == nil { firstTime = time }
    if let lastFrame, time - lastFrame > 0.10 { flushPending() }
    lastFrame = time
    // Keep encoding every frame, but defer the next full-zone search until
    // the launch burst (nine post-impact frames at 240 fps) has cleared.
    guard time - lastImpact >= 0.060 else { return }
    let state = observeBall(pixel, at: time)
    if state == .checking, pending == nil, let ball = trigger.center, let now = info() {
      pending = Pending(time: time, ball: ball, up: up, info: now, date: Date())
    }
    if state == .departed, let ball = trigger.center, let now = pending?.info ?? info() {
      let impact = trigger.impactTime ?? time
      let origin = pending?.time ?? time
      let date = (pending?.date ?? Date()).addingTimeInterval(impact - origin)
      save(Pending(time: impact, ball: ball, up: pending?.up ?? up, info: now, date: date))
    }
    if state != .checking { pending = nil }
    let warming = time - (firstTime ?? time) < 2
    let next: PortraitTrigger.State =
      state == .departed || (state == .armed && warming)
      ? .searching : state
    if next != displayed {
      displayed = next
      switch next {
      case .armed: emit(.armed)
      case .checking: emit(.checking)
      case .lowContrast: emit(.lowContrast)
      case .searching, .departed: emit(.searching)
      }
    }
  }

  private func save(_ candidate: Pending, reviewOnly: Bool = false) {
    let impact = candidate.time
    guard impact - lastImpact > 0.6, zone?.contains(candidate.ball) != false else { return }
    lastImpact = impact
    let date = candidate.date
    var take = makeClip(ball: candidate.ball, up: candidate.up, info: candidate.info, date: date)
    if reviewOnly { take.automatic?.reviewOnly = true }
    let clip = take
    let id = clip.id
    emit(reviewOnly ? .review(id) : .departure(id))
    buffer.save(to: clip.movie, impact: impact, prepare: {
      try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
      try clip.write()
    }) { [emit] result in
      Task.detached(priority: .userInitiated) {
        var saved = clip
        do {
          let offset = try result.get()
          saved.automatic?.offsetSeconds = offset
          saved.requestedAt = date.addingTimeInterval(-offset)
          saved.clock = try await FullSwingClock.read(
            saved.movie, mount: saved.mount, capture: saved.capture)
          try saved.write()
          emit(.saved(saved))
        } catch {
          saved.interrupted = true
          saved.automatic?.failure = error.localizedDescription
          // A rejected request or a failed encoder drain can bypass prepare.
          try? FileManager.default.createDirectory(at: saved.folder, withIntermediateDirectories: true)
          try? saved.write()
          emit(.failed(id, error.localizedDescription))
        }
      }
    }
  }

  func makeClip(ball: Pixel, up: V3, info: CaptureInfo, date: Date) -> FullSwingClip {
    sequence += 1
    // Never use a preview anchor or a floor-line endpoint as the ball.
    let aligned: FullSwingAlignment?
    if zone != nil {
      aligned = try? PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: selected.teeMM, targetLine: zone?.targetLine)
    } else {
      aligned = try? setup.alignment?.translatedBall(
        to: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: selected.teeMM)
    }
    return FullSwingClip(
      id: UUID(), requestedAt: date, club: selected.name, mount: .portrait,
      capture: info, viewpoint: .trailArm, lensCM: setup.lensCM, teeMM: selected.teeMM,
      alignment: aligned, focalPixels: setup.focalPixels, upRaw: [up.x, up.y, up.z],
      configuredReadoutSeconds: setup.configuredReadoutSeconds,
      automatic: .init(
        session: session, sequence: sequence, detectedAt: date, ballRaw: ball, zone: zone),
      foam: setup.foam)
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
