import AVFoundation
import SwiftUI

@MainActor final class CameraLabModel: ObservableObject {
  enum Phase { case loading, ready, starting, recording, saving, unavailable, paused }
  @Published private(set) var phase: Phase = .loading
  @Published private(set) var options: [LabConfiguration] = []
  @Published private(set) var config: LabConfiguration?
  @Published private(set) var primary = LabLens.main
  @Published private(set) var position = PhonePosition.behind
  @Published private(set) var liveReads = false
  @Published private(set) var ball: Pixel?
  @Published private(set) var target: Pixel?
  @Published private(set) var meters: [LabLens: LabMeter] = [:]
  @Published private(set) var startTime: Date?
  @Published private(set) var last: LabReading?
  @Published private(set) var attempts = 0
  @Published private(set) var guide = ""
  @Published private(set) var message: String?
  @Published private(set) var height = 90
  @Published private(set) var limit = ExposureLimit.auto
  private var streams: [LabStream] = []
  private var up: V3?
  @Published private(set) var hasModel = false
  let root: URL
  private(set) var layers: [LabLens: AVSampleBufferDisplayLayer] = [:]
  private let engine = CameraLabEngine()
  private var request = UUID()
  private var background = UIBackgroundTaskIdentifier.invalid
  private var visible = false
  private var shouldResume = false

  init(golfer: UUID?) { root = LabTake.root(for: golfer) }

  var busy: Bool { phase == .starting || phase == .recording || phase == .saving }
  var portrait: Bool { position == .behind }
  var canStart: Bool { phase == .ready && (!liveReads || (setup != nil && placementError == nil)) }

  var placementError: String? {
    guard phase == .ready, let setup else { return nil }
    guard let stream = streams.first(where: { $0.lens == primary }), let up else {
      return "Waiting for the camera angle. Keep the phone steady."
    }
    do {
      let watch = LabBallWatch(stream: stream, setup: setup)
      _ = try watch.initialGeometry(up: up)
      return nil
    } catch { return error.localizedDescription }
  }
  var setup: LabReadSetup? {
    guard liveReads, let ball, let target else { return nil }
    return LabReadSetup(ball: ball, target: target, height: Double(height) / 100)
  }

  func resume() {
    guard !visible else { return }
    visible = true
    if busy { shouldResume = true; return }
    if config != nil { open(); return }
    phase = .loading
    let id = UUID()
    request = id
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-cameraLabFixture") {
        let single: [[LabLens]] = [[.main], [.ultraWide], [.main, .ultraWide]]
        options = single.flatMap { lenses in
          [1080, 720].flatMap { h in
            [240, 120, 60, 30].filter { lenses.count == 1 || $0 <= 60 }.map {
              LabConfiguration(lenses: lenses, width: h == 1080 ? 1920 : 1280, height: h, fps: $0)
            }
          }
        }
        config = LabConfiguration.preferred(options)
        hasModel = true
        open()
        return
      }
    #endif
    Task {
      let allowed = await AVCaptureDevice.requestAccess(for: .video)
      guard id == request, visible else { return }
      guard allowed else {
        phase = .unavailable
        message = "Allow camera access for Dimple in Settings."
        return
      }
      let (choices, installed) = await Task.detached {
        (CameraLabCapture.options(), FlightDetector.installed != nil)
      }.value
      guard id == request, visible else { return }
      hasModel = installed
      options = choices
      guard let initial = LabConfiguration.preferred(choices), let first = initial.lenses.first else {
        phase = .unavailable
        message = "No compatible rear camera. Use Camera Lab on an iPhone."
        return
      }
      config = initial
      primary = first
      open()
    }
  }

  func pause() {
    guard visible else { return }
    visible = false
    shouldResume = false
    if busy {
      if background == .invalid {
        background = UIApplication.shared.beginBackgroundTask(withName: "Save Camera Lab take") { [weak self] in
          self?.endBackground()
        }
      }
    } else {
      request = UUID()
      phase = .paused
    }
    engine.close()
    clearMarks()
  }

  private func endBackground() {
    if background != .invalid {
      UIApplication.shared.endBackgroundTask(background)
      background = .invalid
    }
  }

  func retry() {
    guard !busy else { return }
    visible = false
    resume()
  }

  func configure(_ setting: LabConfiguration, position: PhonePosition, primary: LabLens,
                 liveReads: Bool, height: Int, limit: ExposureLimit) {
    guard !busy, options.contains(setting),
      setting.accepts(position: position, primary: primary, liveReads: liveReads) else { return }
    let changed = setting != config || self.limit != limit
    self.limit = limit
    if changed || self.primary != primary || self.position != position || self.liveReads != liveReads {
      clearMarks()
    }
    config = setting
    self.position = position
    self.primary = primary
    self.liveReads = liveReads && setting.fps >= 60 && hasModel
    self.height = height
    message = nil
    DimpleOrientation.apply(portrait ? nil : .horizontal)
    if changed || phase == .unavailable { open() }
  }

  func clearMarks() {
    message = nil
    ball = nil
    target = nil
    last = nil
    guide = ""
    attempts = 0
  }

  func mark(_ pixel: Pixel) {
    guard phase == .ready, liveReads, target == nil else { return }
    if let ball {
      guard ball.distance(pixel) >= 36 else {
        message = "Tap farther along the target line."
        return
      }
      target = pixel
    } else {
      ball = pixel
    }
    message = nil
  }

  func record() {
    if phase == .recording {
      phase = .saving
      engine.stop()
    } else if canStart, let config {
      phase = .starting
      last = nil
      attempts = 0
      guide = liveReads ? "Looking for the ball…" : ""
      message = nil
      engine.start(config, primary: primary, setup: setup, position: position, root: root)
    }
  }

  private func open() {
    guard visible, let config else { return }
    let id = UUID()
    request = id
    phase = .loading
    message = nil
    meters = [:]
    up = nil
    streams = []
    layers = Dictionary(uniqueKeysWithValues: config.lenses.map { ($0, AVSampleBufferDisplayLayer()) })
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-cameraLabFixture") {
        phase = .unavailable
        message = "Preview requires an iPhone."
        return
      }
    #endif
    engine.open(config, limit: limit, previews: layers.mapValues(\.sampleBufferRenderer)) { [weak self] event in
      guard let self, self.request == id else { return }
      self.handle(event)
    }
  }

  private func handle(_ event: CameraLabEngine.Event) {
    switch event {
    case .ready: phase = .ready
    case .meters(let stats, let active, let gravity):
      streams = active
      up = gravity
      meters = stats
    case .unavailable(let error):
      phase = .unavailable
      message = error
      endBackground()
    case .started(let date): phase = .recording; startTime = date
    case .guide(let text): guide = text
    case .reading(let measurement): attempts += 1; last = measurement
    case .saving: phase = .saving
    case .finished(let error, let open):
      phase = visible ? (open ? .ready : .unavailable) : .paused
      message = error ?? "Saved to Takes"
      startTime = nil
      guide = ""
      endBackground()
      if shouldResume {
        shouldResume = false
        self.open()
      }
    }
  }
}
