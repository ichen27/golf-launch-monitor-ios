import AVFoundation
import Foundation
import simd

/// Called exclusively on the camera's sample queue, except for setClub.
/// The camera rolls continuously while any earlier movie is being analyzed.
final class PortraitMonitor {
  enum Event {
    case searching, armed
    case departure(UUID)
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
  private var club: String
  private var stopped = false
  private var sequence: Int
  private var firstTime: Double?
  private var armed = false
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
    self.club = setup.club
    self.emit = emit
    self.zone = zone
    if let zone {
      guard zone.valid else { throw Issue("Redraw the hitting zone.") }
      trigger = try PortraitTrigger(zone: zone)
    } else if let mark = setup.alignment?.ballRaw ?? ballOnly {
      trigger = try PortraitTrigger(ballRaw: mark)
    } else {
      throw Issue("Select the hitting zone.")
    }
    buffer = try PortraitBuffer(fps: setup.capture.fps) { message in emit(.stopped(message)) }
  }

  func setClub(_ name: String) {
    lock.withLock { club = name }
  }

  func stop() {
    guard !stopped else { return }
    stopped = true
    buffer.stop()
  }

  func observe(
    _ sample: CMSampleBuffer, pixel: CVPixelBuffer, up: V3, info: @autoclosure () -> CaptureInfo?
  ) {
    guard !stopped else { return }
    guard FullSwingMount(up: up) == .portrait, setup.upRaw.count == 3,
      zone != nil || simd_distance(up, V3(setup.upRaw)) < 0.035
    else {
      stop()
      emit(.stopped("Phone moved. Stand it upright and check the hitting area."))
      return
    }
    let time = sample.presentationTimeStamp.seconds
    buffer.append(sample)
    if firstTime == nil { firstTime = time }
    let state = trigger.observe(pixel, at: time)
    let ready = state == .armed && time - (firstTime ?? time) >= 2
    if ready != armed {
      armed = ready
      emit(ready ? .armed : .searching)
    }
    guard state == .departed, time - lastImpact > 0.6,
      let now = info()
    else { return }
    let impact = trigger.impactTime ?? time
    lastImpact = time
    sequence += 1
    let id = UUID()
    let date = Date().addingTimeInterval(impact - time)
    // Never use a preview anchor as the ball. Zone sessions derive their
    // camera-relative aim from the actual resting position on each swing.
    guard let ball = trigger.center, zone?.contains(ball) != false else { return }
    let aligned: FullSwingAlignment?
    if zone != nil {
      aligned = try? PortraitGeometry.zoneAlignment(
        ballRaw: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: setup.teeMM ?? 0)
    } else {
      aligned = try? setup.alignment?.translatedBall(
        to: ball, up: up, focal: setup.focalPixels / 2,
        lensCM: setup.lensCM ?? 90, teeMM: setup.teeMM ?? 0)
    }
    let clip = FullSwingClip(
      id: id, requestedAt: date, club: lock.withLock { club }, mount: .portrait,
      capture: now, viewpoint: .trailArm, lensCM: setup.lensCM, teeMM: setup.teeMM,
      alignment: aligned, focalPixels: setup.focalPixels, upRaw: [up.x, up.y, up.z],
      configuredReadoutSeconds: setup.configuredReadoutSeconds,
      automatic: .init(
        session: session, sequence: sequence, detectedAt: date, ballRaw: ball, zone: zone))
    emit(.departure(id))
    do {
      try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
      try clip.write()
    } catch {
      emit(.failed(id, error.localizedDescription))
      return
    }
    buffer.save(to: clip.movie, impact: impact) { [emit] result in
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
          try? saved.write()
          emit(.failed(id, error.localizedDescription))
        }
      }
    }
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
