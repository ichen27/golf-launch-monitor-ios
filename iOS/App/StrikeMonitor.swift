import SwiftUI

extension StrikeAttempt {
  func image(at index: Int) -> CGImage? {
    guard burst.frames.indices.contains(index),
      let provider = CGDataProvider(data: burst.frames[index].pixels as CFData)
    else { return nil }
    return CGImage(
      width: burst.width, height: burst.height, bitsPerComponent: 8, bitsPerPixel: 8,
      bytesPerRow: burst.width, space: CGColorSpaceCreateDeviceGray(),
      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue), provider: provider,
      decode: nil, shouldInterpolate: true, intent: .defaultIntent)
  }
}

private final class StrikeConfig {
  private let lock = NSLock()
  private var aim: StrikeProcessor.Aim?
  private var revision = 0
  private var marked = false

  func snapshot() -> (StrikeProcessor.Aim?, Int, Bool) { lock.withLock { (aim, revision, marked) } }
  func set(_ value: StrikeProcessor.Aim?, marked: Bool = false) {
    lock.withLock {
      revision += 1
      aim = value
      self.marked = marked
    }
  }
}

@MainActor final class StrikeMonitor: ObservableObject {
  let close, closeDriver: Bool
  private let camera: StrikeCamera
  private let config = StrikeConfig()
  @Published private(set) var preview: CGImage?
  @Published private(set) var status: String?
  @Published private(set) var rate = 0
  @Published private(set) var update: StrikeProcessor.Update?
  static let zoneRadius = 84
  @Published private(set) var zoneCenter: CGPoint
  @Published private(set) var marking = false
  @Published private(set) var firstMark: CGPoint?
  @Published private(set) var target: CGPoint?
  @Published private(set) var markError: String?
  @Published var useFoam = Session.liveProfile() != nil {
    didSet {
      SetupBallPreference.save(useFoam ? SetupBallPreference.foamProfile() : nil)
      camera.setFoamExposure(useFoam)
      refresh()
    }
  }
  @Published private(set) var attempt: StrikeAttempt?
  @Published private(set) var reviewing = false
  @Published private(set) var saveStatus = ""
  @Published var autoSave = false
  @Published var opticalEnabled = false {
    didSet { refresh() }
  }
  @Published private(set) var count = 0
  @Published private(set) var direction = 1.0
  @Published var index = 0
  private var active = false

  init(close: Bool = false, closeDriver: Bool = false) {
    self.close = close
    self.closeDriver = close && closeDriver
    zoneCenter = close ? CGPoint(x: 400, y: 335) : CGPoint(x: 320, y: 270)
    camera = StrikeCamera(close: close)
    let processor = StrikeProcessor(close: close, closeDriver: closeDriver)
    camera.onFrame = { [weak self, config] luma, w, h, stride, time, fov, tilt, roll, exposure, chroma in
      let (aim, revision, marked) = config.snapshot()
      guard
        let update = processor.observe(
          luma: luma, width: w, height: h, stride: stride, time: time, fov: fov,
          tilt: tilt, roll: roll, aim: aim, revision: revision, exposure: exposure, chroma: chroma)
      else { return }
      let result = update.burst.map { StrikeAttempt($0, opticalEnabled: marked) }
      DispatchQueue.main.async {
        guard let self, self.active, config.snapshot().1 == revision, !self.reviewing else {
          return
        }
        self.update = update
        if let result {
          self.count += 1
          self.attempt = result
          self.saveStatus = ""
          if self.autoSave { self.save() }
        }
      }
    }
    camera.onPreview = { [weak self] in self?.preview = $0 }
    camera.onRate = { [weak self] in self?.rate = $0 }
    camera.onStatus = { [weak self] error in
      self?.stop()
      self?.status = error
    }
  }

  func start() {
    guard !active, !reviewing else { return }
    active = true
    status = nil
    camera.setFoamExposure(useFoam)
    refresh()
    camera.start()
  }

  func stop() {
    active = false
    config.set(nil)
    camera.stop()
    preview = nil
    rate = 0
    update = nil
  }

  private func refresh() {
    let aim = StrikeProcessor.Aim(
      x: zoneCenter.x, y: zoneCenter.y, direction: direction, zoneRadius: Self.zoneRadius,
      foam: useFoam ? SetupBallPreference.foamProfile() : nil, editing: marking)
    config.set(aim, marked: !close && !useFoam && opticalEnabled)
    update = nil
  }

  func toggleAim() {
    marking = !marking && target == nil
    firstMark = nil
    target = nil
    markError = nil
    refresh()
  }

  func mark(_ point: CGPoint) {
    if marking {
      guard let firstMark else {
        self.firstMark = point
        return
      }
      // Direction selects the tracking side. The launch model still assumes
      // the prescribed mount, so a vertical line cannot calibrate a new yaw.
      let dx = point.x - firstMark.x
      guard abs(dx) >= 90, abs(point.y - firstMark.y) <= abs(dx) * 0.6 else {
        markError = "Tap farther along the mat, across the screen."
        return
      }
      guard !close || dx > 0 else {
        markError = "This mount needs the target to the right."
        return
      }
      direction = dx > 0 ? 1 : -1
      target = point
      marking = false
      markError = nil
    } else {
      let r = CGFloat(Self.zoneRadius)
      zoneCenter = CGPoint(x: min(959 - r, max(r, point.x.rounded())),
                           y: min(539 - r, max(r, point.y.rounded())))
    }
    refresh()
  }

  func turn() {
    guard !close else { return }
    direction *= -1
    zoneCenter.x = 959 - zoneCenter.x
    firstMark = nil
    target = nil
    marking = false
    markError = nil
    refresh()
  }

  func review() {
    guard let attempt else { return }
    stop()
    reviewing = true
    index = attempt.burst.departure
  }

  func resume() {
    reviewing = false
    start()
  }

  func save() {
    guard let attempt, saveStatus.isEmpty else { return }
    let folder = close ? "Horizontal Close" : "Strike"
    saveStatus = "Saving…"
    Task {
      let error = await Task.detached(priority: .utility) { () -> String? in
        do {
          let directory = URL.documentsDirectory
          if let free = try directory.resourceValues(forKeys: [.volumeAvailableCapacityKey])
            .volumeAvailableCapacity,
            free < 256 * 1024 * 1024
          {
            return "Low storage. Burst not saved."
          }
          try attempt.burst.save(
            in: directory.appendingPathComponent(folder), readings: attempt.readings)
          return nil as String?
        } catch { return error.localizedDescription }
      }.value
      if error != nil { autoSave = false }
      guard self.attempt?.burst.id == attempt.burst.id else { return }
      saveStatus = error ?? "Saved in Files · \(folder) folder"
    }
  }

  var guidance: String {
    if let status { return status }
    if marking {
      return markError ?? (firstMark == nil
        ? "Tap a point on the mat near the ball."
        : "Tap a second point toward the target.")
    }
    guard let update else { return "Starting camera…" }
    let found = update.detected == nil ? "" : "Ball found · "
    if let adjustment = StrikeProcessor.alignment(
      tilt: update.tilt, roll: update.roll, close: close)
    {
      return found + adjustment
    }
    if let error = update.placementError { return found + error }
    if let ball = update.ball {
      if useFoam { return "Ball locked · Ready for foam review" }
      if close {
        guard TrailImpact.usableExposure(update.exposure) else {
          return found + (update.exposure > 0 ? "Add light for impact detail" : "Waiting for shutter speed")
        }
        return "Ball locked · Ready"
      }
      if ball.diameter > 26 { return "Ball locked · Move back for more flight" }
      if ball.diameter < 13 { return "Ball locked · Move closer for detail" }
      return "Ball locked · Ready"
    }
    return useFoam ? "Place the foam ball in the box · Keep the club clear"
      : "Place a white ball in the box · Keep the club clear"
  }
}
