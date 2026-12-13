import AVFoundation
import SwiftUI
import simd

final class Session: ObservableObject {
  enum Phase { case setup, ready, recording, processing }
  @Published var phase: Phase = .setup
  @Published var calibration = Calibration.initial
  @Published var preview: CGImage?
  @Published var format: CaptureInfo?
  @Published var demo = true
  @Published var reference = Reference()
  @Published var saved = Store.list()
  @Published var selected: Shot?
  @Published var notice: String?
  @Published var seconds = 0
  @Published var example = Example.iron
  enum Example: String, CaseIterable {
    case iron = "Outdoor iron"
    case drive = "Indoor drive"
    case practice = "Practice swing"
    var prefix: String { self == .iron ? "" : self == .drive ? "Drive/" : "Practice/" }
  }
  @Published var hasBall = false
  @Published var movement = false
  private var timer: Timer?
  private var active = false
  private var lockUp: V3?
  private var request = 0
  private let camera = Camera()
  var busy: Bool { phase == .recording || phase == .processing }

  func loadReplay() {
    guard !busy else { return }
    request += 1
    camera.stop()
    demo = true
    phase = .setup
    movement = false

    lockUp = nil
    do {
      calibration = try Assets.replay(example.prefix)
      preview = UIImage(contentsOfFile: Assets.file(example.prefix + "Preview.jpg").path)?.cgImage
      hasBall = true
      format = CaptureInfo(
        fps: 240, width: 960, height: 540, exposure: 0, iso: 0, camera: example.rawValue, demo: true
      )
    } catch { notice = error.localizedDescription }
  }
  func enter() {
    guard !active else { return }
    active = true
    if demo { if preview == nil { loadReplay() } } else { startLive() }
  }
  func leave() {
    active = false
    if phase == .recording {
      movement = true
      stop()
    }
    if !demo {
      request += 1
      camera.stop()
      if phase == .ready { phase = .setup }
    }
  }
  func startLive() {
    guard !busy else { return }
    request += 1
    let current = request
    AVCaptureDevice.requestAccess(for: .video) { [weak self] ok in
      DispatchQueue.main.async {
        guard let self, self.request == current else { return }
        guard ok else {
          self.notice = "Enable Camera access in Settings to record. Replay is still available."
          return
        }
        self.demo = false
        self.phase = .setup
        self.calibration = .initial
        self.preview = nil
        self.hasBall = false
        self.format = nil
        self.movement = false
        self.camera.start(
          preview: { [weak self] frame, up, f, mark, info in
            guard let self, self.request == current, !self.demo else { return }
            self.preview = frame
            self.format = info
            if self.phase == .setup {
              self.calibration.up = up
              self.calibration.focal = f
              if !self.hasBall, let mark {
                self.calibration.ball = mark
                self.hasBall = true
              }
            } else if let locked = self.lockUp,
              simd_distance(up, locked) > 0.016 && self.phase != .processing
            {
              self.movement = true
              if self.phase == .ready {
                self.phase = .setup
                self.hasBall = false
                self.notice = "Phone tilt changed. Check both markers and lock alignment again."
              }
            }
          },
          failed: { [weak self] message in
            guard let self, self.request == current else { return }
            self.loadReplay()
            self.notice = message
          })
      }
    }
  }
  func lock() {
    do {
      guard hasBall, format != nil else {
        throw Issue("Drag the ball marker onto the resting ball.")
      }
      _ = try calibration.solve()
      movement = false
      lockUp = calibration.up
      phase = .ready
    } catch { notice = error.localizedDescription }
  }

  func capture() {
    guard phase == .ready, let info = format else { return }
    var shot = Shot(calibration: calibration, capture: info, reference: reference)
    do {
      if demo {
        shot.reference = Reference()
        shot.reference.environment = example == .iron ? "Outdoor" : "Indoor"
        shot.reference.club = example == .iron ? "Iron" : "Driver"
        shot.reference.outcome = example == .practice ? "Practice" : "Strike"
      }
      shot.error = "Recording incomplete"
      try shot.save()
      shot.error = nil
      if demo {
        try FileManager.default.copyItem(
          at: Assets.file(example.prefix + "Replay.mov"), to: shot.movie)
        finish(shot, error: nil)
      } else {
        phase = .recording
        seconds = 0
        let current = shot
        camera.record(to: shot.movie) { [weak self] error in self?.finish(current, error: error) }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
          guard let self else { return }
          self.seconds += 1
          if self.seconds >= 8 { self.stop() }
        }
      }
    } catch {
      notice = error.localizedDescription
      saved = Store.list()
      phase = .setup
    }
  }
  func stop() {
    guard phase == .recording else { return }
    timer?.invalidate()
    phase = .processing
    camera.end()
  }
  private func finish(_ item: Shot, error: String?) {
    timer?.invalidate()
    phase = .processing
    let moved = movement
    Task { @MainActor in
      var shot = item
      do {
        if let error { throw Issue(error) }
        var analysis = try await Analyzer.analyze(item.movie, calibration: item.calibration)
        if moved {
          analysis.launch = nil
          analysis.status = "Phone moved · capture only"
        }
        shot.analysis = analysis
      } catch { shot.error = error.localizedDescription }
      do {
        try shot.save()
        saved = Store.list()
        selected = shot
      } catch { notice = error.localizedDescription }
      phase = .setup
      if !demo { hasBall = false }
    }
  }
  func update(_ shot: Shot) throws {
    try shot.save()
    saved = Store.list()
    if !shot.capture.demo {
      reference = Reference()
      reference.player = shot.reference.player
      reference.club = shot.reference.club
      reference.environment = shot.reference.environment
      reference.ballType = shot.reference.ballType
    }
  }
}
