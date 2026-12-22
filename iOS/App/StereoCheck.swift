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

  /// Main is opening in the recorder. Consume the AR view exactly once,
  /// with no extra camera session between the mounted scan and the probe.
  func runAR(scan: MatScanSnapshot,
    probe: @escaping (@escaping (Result<StereoProbe.Sample, Error>) -> Void) -> Void,
    finish: @escaping (StereoTrial) -> Void) {
    let id = UUID()
    token = id
    let image = scan.takeReference()
    let position = scan.position.rawValue, height = scan.heightMeters, up = scan.sensorUp
    probe { [weak self] sample in
      let now = ProcessInfo.processInfo.systemUptime
      DispatchQueue.global(qos: .userInitiated).async { [weak self] in
        let trial = Self.analyzeAR(image: image, position: position, height: height,
          up: up, sample: sample, now: now)
        DispatchQueue.main.async { [weak self] in
          guard let self, self.token == id else { return }
          self.token = nil
          finish(trial)
        }
      }
    }
  }

  nonisolated static func analyzeAR(image: MatScanImage?, position: String, height: Double,
    up: V3, sample: Result<StereoProbe.Sample, Error>, now: Double) -> StereoTrial {
    var trial = StereoTrial()
    trial.version = image?.alignedMotionUp == nil ? 10 : 11
    let reference = image.map { frame -> StereoFrame in
      let m = frame.intrinsics
      return StereoFrame(width: frame.width, height: frame.height, luma: frame.luma,
        fx: Double(m[0].x), fy: Double(m[1].y), cx: Double(m[2].x), cy: Double(m[2].y), pts: frame.time)
    }
    trial.ar = .init(heightMeters: height, up: V3(up.x, -up.y, up.z),
      scanPosition: position, reference: reference.map(StereoTrial.Lens.init))
    guard let reference, let cropped = trial.referenceLens, (0...12).contains(now - reference.pts)
    else {
      trial.captureFailure = "The AR view expired. Scan again and keep the stand still."
      return trial
    }
    trial.switchSeconds = now - reference.pts
    switch sample {
    case .failure(let error):
      trial.highSpeedFailure = error.localizedDescription
    case .success(let current):
      trial.recordMain(current)
      guard current.rate == 240, current.cadence.sustained240 else { return trial }
      guard current.earlierUps.count == current.earlierFrames.count else {
        trial.highSpeedFailure = "Missing motion samples. Keep the phone steady and scan again."
        return trial
      }
      let frames = current.earlierFrames + [current.frame]
      var mapping = StereoTrial.ARMapping(frameTimes: frames.map(\.pts))
      let readings = current.earlierUps + [current.up]
      if let before = image?.alignedMotionUp, let time = image?.motionTime, let ar = trial.ar {
        let motion = StereoTrial.ARMotion(baseline: V3(before.x, -before.y, before.z),
          baselineTime: time, readings: readings, times: current.earlierMotionTimes + [current.motionTime])
        trial.arMotion = motion
        if let drift = motion.supportedDrift(ar: ar, frames: mapping.frameTimes) {
          trial.gravityDriftDegrees = drift
        } else {
          trial.gravityDriftDegrees = motion.drifts.max()
          trial.invalidated = true
        }
      } else {
        // No reliable motion baseline. Keep the original conservative check.
        for direction in readings { trial.checkGravity(direction) }
      }
      // Even if motion vetoes the transfer, report what the images showed.
      // An accepted image match by itself can never authorize geometry.
      trial.handoff = StereoHandoff.arView(reference: reference, frames: frames, cadence: current.cadence,
        measured: current.measured, cropped: cropped, portrait: position == "behind", mapping: &mapping)
      trial.arMapping = mapping
    }
    return trial
  }

  func run(camera: Camera, horizontal: Bool = false, startMain: @escaping () -> Void,
    finish: @escaping (StereoTrial) -> Void) {
    run(horizontal: horizontal, release: { ready in camera.releaseForScan { ready() } },
      startMain: startMain, probe: camera.checkStereoHandoff, finish: finish)
  }

  func run(horizontal: Bool, release: (@escaping () -> Void) -> Void, startMain: @escaping () -> Void,
    probe: @escaping (@escaping (Result<StereoProbe.Sample, Error>) -> Void) -> Void,
    finish: @escaping (StereoTrial) -> Void) {
    let id = UUID()
    token = id
    release { [weak self] in
      guard let self, self.token == id else { return }
      self.collecting = true
      self.capture.start(horizontal: horizontal) { [weak self] result, pairing in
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
            trial.pairing = pairing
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
      trial.recordMain(current)
      if let last = pairs.last {
        trial.checkGravity(current.up)
        let stable = pairs.count >= 3 && current.rate == 240 && current.cadence.sustained240
          && !trial.invalidated && pairs.allSatisfy {
            abs($0.main.fx / last.main.fx - 1) <= 0.005
              && abs($0.main.fy / last.main.fy - 1) <= 0.005
              && abs($0.main.cx - last.main.cx) <= 2 && abs($0.main.cy - last.main.cy) <= 2
          }
        trial.handoff = StereoHandoff.mainView(reference: last.main, current: current.frame,
          measured: current.measured, stable: stable, portrait: last.up.x < -0.65)
        if !current.measured {
          trial.nominalHandoff = StereoHandoff.verify(reference: last.main, current: current.frame,
            portrait: last.up.x < -0.65)
        }
      }
    case .failure(let error):
      trial.highSpeedFailure = error.localizedDescription
    }
    if let first = pairs.first, let last = pairs.last, pairs.count >= 3 {
      trial.stillness = StereoHandoff.verify(
        reference: first.main, current: last.main, maxDriftPixels: 2, portrait: last.up.x < -0.65)
      let estimate = StereoFloor.compare(pairs)
      trial.floor = estimate.floor
      trial.sparseFloor = estimate.sparse
    }
    return trial
  }
}

extension StereoCalibration {
  /// Derive the same explanation for live setup and the saved shot. The two
  /// image checks share a matcher, so its reason alone cannot identify the stage.
  var setupFailure: String { trial.failureMessage(invalidation: invalidationReason) }
}

extension StereoTrial {
  fileprivate mutating func recordMain(_ current: StereoProbe.Sample) {
    self.highSpeed = .init(current.frame)
    self.measuredIntrinsics = current.measured
    self.configuredFPS = current.rate
    self.cadence = current.cadence
    self.startupCadence = current.startupCadence
    self.handoffExposureSeconds = current.exposureSeconds
    self.handoffISO = current.iso
    self.deliveredFPS = current.cadence.fps
  }

  fileprivate func failureMessage(invalidation: String?) -> String {
    if let captureFailure { return captureFailure }
    let floorFound = isAR ? "AR height wasn’t used. " :
      (floor?.accepted == true ? "Floor detected. Stereo height wasn’t used. " : "")
    if let highSpeedFailure { return floorFound + highSpeedFailure }
    if configuredFPS == 120 { return floorFound + "Main ran at 120 fps. 3D setup needs 240 fps." }
    if let invalidation { return invalidation }
    if invalidated {
      if isAR, handoff?.accepted == true {
        return "The views matched, but motion readings didn’t confirm a steady stand. Let the phone settle and rescan."
      }
      if isAR, let handoff, !handoff.accepted {
        return "Motion was uncertain. " + handoff.reason
      }
      return floorFound + "Couldn’t confirm the phone stayed still. Keep the stand steady."
    }
    if let stillness, !stillness.accepted {
      let reason = "Couldn’t verify a steady view before switching to 240 fps."
      return floorFound + reason + (stillness.reason.isEmpty ? "" : " " + stillness.reason)
    }
    if let floor, !floor.accepted {
      let issue = "Couldn’t verify the floor." + (floor.reason.isEmpty ? "" : " " + floor.reason)
      if let handoff, !handoff.accepted {
        return issue + " " + (handoff.reason.isEmpty ? "Main view unverified." : handoff.reason)
      }
      return issue
    }
    if configuredFPS != 240 || cadence?.sustained240 != true {
      return floorFound + "Main couldn’t maintain 240 fps."
    }
    if let handoff, !handoff.accepted {
      let reason = "Couldn’t match the Main view at 240 fps."
      return floorFound + reason + (handoff.reason.isEmpty ? "" : " " + handoff.reason)
    }
    return "Couldn’t verify the camera height for this position."
  }

  func setupMessage(calibration: StereoCalibration?) -> String {
    let rate = (deliveredFPS ?? cadence?.fps).map { String(format: "Main %.1f fps", $0) }
    if let h = calibration?.heightMeters {
      return (rate.map { $0 + " · " } ?? "")
        + sourceName + String(format: " height %.1f cm. Align the target before play.", h * 100)
    }
    let reason = failureMessage(invalidation: calibration?.invalidationReason)
    return (rate.map { $0 + "\n\n" } ?? "") + reason + "\n\nYou can also enter the height manually."
  }

  func writeReport() throws {
    let root = URL.documentsDirectory.appending(path: "StereoChecks", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .millisecondsSince1970
    try encoder.encode(self).write(to: root.appending(path: id.uuidString + ".json"), options: .atomic)
  }
}
