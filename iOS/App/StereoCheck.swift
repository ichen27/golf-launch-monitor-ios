import Foundation
import simd

/// Camera ownership changes on the recorder's main actor. Image matching runs off it.
@MainActor final class StereoCheck {
  private let capture = StereoCapture()
  private var token: UUID?
  private var cancelling = false
  private var collecting = false
  private var restart: (() -> Void)?

  func cancel() {
    token = nil
    restart = nil
    if collecting {
      cancelling = true
      capture.cancel()
    }
  }

  func waitForRelease(_ start: @escaping () -> Void) -> Bool {
    guard cancelling else { return false }
    restart = start
    return true
  }

  func run(camera: Camera, startMain: @escaping () -> Void,
    finish: @escaping (StereoTrial) -> Void) {
    run(release: { ready in camera.releaseForScan { ready() } },
      startMain: startMain, probe: camera.checkStereoHandoff, finish: finish)
  }

  func run(release: (@escaping () -> Void) -> Void, startMain: @escaping () -> Void,
    probe: @escaping (@escaping (Result<StereoProbe.Sample, Error>) -> Void) -> Void,
    finish: @escaping (StereoTrial) -> Void) {
    let id = UUID()
    token = id
    release { [weak self] in
      guard let self, self.token == id else { return }
      self.collecting = true
      self.capture.start { [weak self] result in
        guard let self else { return }
        self.collecting = false
        self.cancelling = false
        guard self.token == id else {
          let start = self.restart
          self.restart = nil
          start?()
          return
        }
        let switchTime = ProcessInfo.processInfo.systemUptime
        startMain()
        // The recorder requests access asynchronously. Register now so a
        // missing or stalled stream also produces a bounded failure.
        probe { [weak self] sample in
          let elapsed = ProcessInfo.processInfo.systemUptime - switchTime
          DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var trial = Self.analyze(result, sample)
            trial.switchSeconds = elapsed
            let report = trial
            DispatchQueue.main.async { [weak self] in
              guard let self, self.token == id else { return }
              self.token = nil
              finish(report)
            }
          }
        }
      }
    }
  }

  nonisolated static func analyze(_ capture: Result<[StereoPair], Error>,
    _ sample: Result<StereoProbe.Sample, Error>) -> StereoTrial {
    var trial = StereoTrial()
    let pairs: [StereoPair]
    switch capture {
    case .success(let value):
      pairs = value
      trial.pairs = pairs.map(StereoTrial.Pair.init)
    case .failure(let error):
      trial.captureFailure = error.localizedDescription
      pairs = []
    }
    switch sample {
    case .success(let current):
      trial.highSpeed = .init(current.frame)
      trial.measuredIntrinsics = current.measured
      trial.configuredFPS = current.rate
      trial.cadence = current.cadence
      trial.deliveredFPS = current.cadence.fps
      if let last = pairs.last {
        trial.checkGravity(current.up)
        let stable = pairs.count >= 3 && current.rate == 240 && current.cadence.sustained240
          && !trial.invalidated && pairs.allSatisfy {
            abs($0.main.fx / last.main.fx - 1) <= 0.005
              && abs($0.main.fy / last.main.fy - 1) <= 0.005
              && abs($0.main.cx - last.main.cx) <= 2 && abs($0.main.cy - last.main.cy) <= 2
          }
        trial.handoff = StereoHandoff.mainView(reference: last.main, current: current.frame,
          measured: current.measured, stable: stable)
        if !current.measured {
          trial.nominalHandoff = StereoHandoff.verify(reference: last.main, current: current.frame)
        }
      }
    case .failure(let error):
      trial.highSpeedFailure = error.localizedDescription
    }
    if let first = pairs.first, let last = pairs.last, pairs.count >= 3 {
      trial.stillness = StereoHandoff.verify(
        reference: first.main, current: last.main, maxDriftPixels: 2)
      let estimate = StereoFloor.compare(pairs)
      trial.floor = estimate.floor
      trial.sparseFloor = estimate.sparse
    }
    return trial
  }
}

extension StereoTrial {
  func setupMessage(calibration: StereoCalibration?) -> String {
    let rate = deliveredFPS.map { String(format: "Main %.1f fps", $0) } ?? "Main unavailable"
    if let h = calibration?.heightMeters {
      return rate + String(format: " · Stereo height %.1f cm. Align the target before play.", h * 100)
    }
    let mismatch = [stillness, handoff].compactMap { $0 }.first { !$0.accepted }
    let issue = calibration?.invalidationReason ?? captureFailure ?? highSpeedFailure ?? mismatch?.reason
    let reason = issue ?? (handoffPassed ? floor?.reason : nil)
      ?? "Couldn’t verify the same Main view at 240 fps."
    let status = handoffPassed ? rate + " · Main view matched" : rate
    return status + "\n\n" + reason + "\n\nRetry Stereo check or use manual height."
  }

  func writeReport() throws {
    let root = URL.documentsDirectory.appending(path: "StereoChecks", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .millisecondsSince1970
    try encoder.encode(self).write(to: root.appending(path: id.uuidString + ".json"), options: .atomic)
  }
}
