import AVFoundation
import CoreMotion
import UIKit
import simd

extension ExposureLimit {
  // The stationary Main comparison uses Behind's exposure policy in every
  // position, including when the impact tracker needs a much faster shutter.
  var setupLimit: Self { self == .auto ? .twoMS : self }

  // Invalid resets the camera default. Never ask AVFoundation for an unsupported duration.
  func duration(minimum: CMTime, maximum: CMTime, frame: CMTime) -> CMTime {
    guard let milliseconds, minimum.isNumeric, maximum.isNumeric, frame.isNumeric,
      minimum > .zero, minimum <= maximum, minimum <= frame
    else { return .invalid }
    let requested = CMTime(value: Int64(milliseconds), timescale: 1000)
    guard minimum <= requested else { return .invalid }
    return min(requested, maximum, frame)
  }
}

/// Intrinsics in the 960-wide analysis image. The Main setup uses horizontal
/// focal length only. Lead Ultra Wide also preserves the principal point.
struct MainCameraOptics {
  static let leadRequirement = "Lead requires the rear 1× Main camera at 1080p and 240 fps."
  // Match the Main render's 37% / 61% address in preview coordinates. This
  // is a starting cue. Measured ball location and gravity take precedence.
  static let leadAddress = CGPoint(x: 355, y: 329)
  static let leadTiltDegrees = 47

  static func supportsLead(width: Int, height: Int, minimum: Double, maximum: Double) -> Bool {
    let target = LabConfiguration.lead
    return width == target.width && height == target.height
      && minimum.isFinite && maximum.isFinite && minimum > 0 && minimum <= maximum
      && minimum <= Double(target.fps) && maximum >= 239.75
  }

  // Some formats advertise the NTSC rate (240000 / 1001). Writing 1/240 s
  // to a fractional-only format would request an unsupported frame duration.
  static func leadDuration(_ format: AVCaptureDevice.Format) throws -> CMTime {
    let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
    let ranges = format.videoSupportedFrameRateRanges.filter {
      supportsLead(width: Int(size.width), height: Int(size.height),
        minimum: $0.minFrameRate, maximum: $0.maxFrameRate)
    }
    guard let best = ranges.max(by: { $0.maxFrameRate < $1.maxFrameRate }) else {
      throw Issue(leadRequirement)
    }
    return best.maxFrameRate >= 240 ? CMTime(value: 1, timescale: 240) : best.minFrameDuration
  }

  // AVFoundation can renegotiate a format when the camera starts. Verify the
  // physical input after the session commits, before reporting a usable setup.
  static func verifyLead(_ device: AVCaptureDevice) throws {
    let size = CMVideoFormatDescriptionGetDimensions(device.activeFormat.formatDescription)
    let target = LabConfiguration.lead
    guard device.deviceType == .builtInWideAngleCamera, device.position == .back,
      device.videoZoomFactor == 1,
      Int(size.width) == target.width, Int(size.height) == target.height,
      abs(1 / device.activeVideoMinFrameDuration.seconds - Double(target.fps)) < 0.5,
      abs(1 / device.activeVideoMaxFrameDuration.seconds - Double(target.fps)) < 0.5
    else { throw Issue(leadRequirement) }
  }

  let focal: Double
  let source: StereoTrial.FocalSource
  var frameK: (fy: Double, cx: Double, cy: Double)?

  var fieldOfView: Double { 360 / .pi * atan(480 / focal) }

  static func format(_ device: AVCaptureDevice) -> Self {
    let active = device.activeFormat
    let corrected = device.isGeometricDistortionCorrectionEnabled
      ? Double(active.geometricDistortionCorrectedVideoFieldOfView) : nil
    return format(nominal: Double(active.videoFieldOfView), corrected: corrected)
  }

  static func format(nominal: Double, corrected: Double?) -> Self {
    if let corrected, corrected > 0, corrected < 180 {
      return Self(focal: 480 / tan(corrected * .pi / 360), source: .correctedFormat)
    }
    return Self(focal: 480 / tan(nominal * .pi / 360), source: .format)
  }

  func reading(_ sample: CMSampleBuffer, width: Int) -> Self {
    let data = CMGetAttachment(sample, key: kCMSampleBufferAttachmentKey_CameraIntrinsicMatrix,
      attachmentModeOut: nil) as? Data
    return reading(matrix: data, width: width)
  }

  func reading(matrix: Data?, width: Int) -> Self {
    guard width > 0, let matrix, matrix.count == MemoryLayout<simd_float3x3>.size else { return self }
    let k = matrix.withUnsafeBytes { $0.loadUnaligned(as: simd_float3x3.self) }
    let scaled = Double(k[0].x) * 960 / Double(width)
    guard (100...4000).contains(scaled), k[1].y.isFinite, k[1].y > 0 else { return self }
    let scale = 960 / Double(width)
    return Self(focal: scaled, source: .frame,
      frameK: (Double(k[1].y) * scale, (Double(k[2].x) + 0.5) * scale - 0.5,
        (Double(k[2].y) + 0.5) * scale - 0.5))
  }

  func lead(format: Self, ultraWide: Bool, width: Int, height: Int, fps: Int,
    corrected: Bool) -> LeadOptics {
    let measured = frameK.flatMap { k -> LeadOptics? in
      guard abs(k.fy / focal - 1) < 0.025, abs(k.cx - 479.5) < 48,
        abs(k.cy - 269.5) < 27, abs(fieldOfView - format.fieldOfView) <= 6 else { return nil }
      return LeadOptics(isUltraWide: ultraWide, width: width, height: height, fps: fps,
        fx: focal, fy: k.fy, cx: k.cx, cy: k.cy, focalSource: .frame,
        formatFOV: format.fieldOfView, distortionCorrection: corrected)
    }
    return measured ?? LeadOptics(isUltraWide: ultraWide, width: width, height: height, fps: fps,
      fx: format.focal, fy: format.focal, cx: 479.5, cy: 269.5, focalSource: format.source,
      formatFOV: format.fieldOfView, distortionCorrection: corrected)
  }
}

/// Sensor-time evidence for one stationary regulation ball. No image bytes
/// leave the existing preview pass. Focal length is in 1920-wide pixels.
struct BallProbeReading {
  let height: Double?
  let center: Pixel
  let time: Double
  let up: V3
  let focal: Double
  let cadence: StereoCadence
  var focalSource: StereoTrial.FocalSource?
  var leadOptics: LeadOptics?

  static func landscape(_ image: CGImage?, at seed: Pixel, time: Double, up: V3, focal: Double,
    cadence: StereoCadence, leadOptics: LeadOptics? = nil) -> Self {
    let fit = image.flatMap {
      BallSilhouette.landscapeFit($0, at: seed, up: up, focal: focal / 2, leadOptics: leadOptics)
    }
    return Self(height: fit?.drop, center: fit?.center ?? seed, time: time,
      up: up, focal: focal, cadence: cadence, focalSource: leadOptics?.focalSource, leadOptics: leadOptics)
  }

  static func measure(_ image: CGImage?, at seed: Pixel, time: Double, up: V3, focal: Double,
    cadence: StereoCadence) -> Self {
    let fit = image.flatMap {
      BallSilhouette.portraitFit($0, at: seed, up: up, focal: focal / 2, foam: nil)
    }
    return Self(height: fit?.height, center: fit?.ball ?? seed, time: time,
      up: up, focal: focal, cadence: cadence)
  }
}

/// Side setups use the same six stable contours. The two mount envelopes
/// and cadence requirements are enforced again in the persisted trial.
struct SideBallWindow {
  static let prompt = "Place one regulation ball flat on the mat, without a tee. Tap its center if needed."
  private var readings = [BallProbeReading]()
  private var misses = 0
  private var accepted = false
  // The last segment means geometry and cadence passed, even when the
  // rolling window already contains six similar silhouettes.
  var stableCount: Int { accepted ? 6 : min(5, readings.count) }

  func shouldProbe(_ candidate: Pixel, current: Pixel?) -> Bool {
    guard let current else { return true }
    return misses >= 4 && current.distance(candidate) > 4
  }
  private(set) var hint = prompt

  mutating func observe(_ sample: BallProbeReading, at seed: Pixel, position: StereoCalibration.Position,
    now: Double = ProcessInfo.processInfo.systemUptime, extendedLead: Bool = false) -> StereoTrial? {
    accepted = false
    guard let height = sample.height, height.isFinite, sample.center.distance(seed) <= 6,
      (0...0.5).contains(now - sample.time), abs(simd_length(sample.up) - 1) < 0.02,
      sample.cadence.last == sample.time, !sample.cadence.invalid
    else {
      readings.removeAll()
      misses += 1
      hint = "Tap the center of the ball. Keep its outline clear and well lit."
      return nil
    }
    misses = 0
    if let last = readings.last, !(0.03...0.50).contains(sample.time - last.time) {
      readings.removeAll()
    }
    if readings.count == 6 { readings.removeFirst() }
    while !readings.allSatisfy({ previous in
      guard let drop = previous.height else { return false }
      if let k = sample.leadOptics {
        guard let prior = previous.leadOptics, prior.sameMount(as: k) else { return false }
      } else if previous.leadOptics != nil { return false }
      return previous.cadence.first == sample.cadence.first && previous.focalSource == sample.focalSource
        && abs(height - drop) <= max(0.015, 0.015 * min(drop, height))
        && sample.center.distance(previous.center) <= 3 && abs(sample.focal - previous.focal) < 0.5
        && simd_distance(previous.up, sample.up) <= 0.006
    }) { readings.removeFirst() }
    readings.append(sample)
    hint = "Hold still · \(readings.count) of 6 readings"
    guard readings.count == 6 else { return nil }
    guard sample.cadence.sustained240 else {
      hint = "Waiting for steady 240 fps video."
      return nil
    }
    hint = "Check the camera angle and height. Keep the whole ball in view."
    let trial = StereoTrial.ballCalibration(heights: readings.compactMap(\.height),
      centers: readings.map(\.center), times: readings.map(\.time), up: sample.up,
      focal: sample.focal, cadence: sample.cadence, position: position, focalSource: sample.focalSource,
      leadOptics: sample.leadOptics, extendedLead: extendedLead)
    accepted = trial != nil
    return trial
  }
}

final class Camera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  private let session = AVCaptureSession()
  private let motion = CMMotionManager()
  private let queue = DispatchQueue(label: "swingscope.capture", qos: .userInitiated)
  private let previewQueue = DispatchQueue(label: "swingscope.preview")
  private let context = CIContext()
  private var finder: Detector?
  private var omniFinder: Detector?
  private var scanPreview = true
  private var device: AVCaptureDevice?
  private var exposureLimit = ExposureLimit.auto
  private var recordingExposure = ExposureLimit.auto
  private var rate = 0
  private var leadRecording = false
  private var previewing = false
  private var lastPreview = -1.0
  private var lastScan = -Double.infinity
  private var recording: Recording?
  private var portrait: PortraitMonitor?
  // AR samples Main frames as little as 32 ms apart. Request a fresh motion
  // reading between them and restore the usual interval on every exit path.
  private var motionInterval: Double { stereoProbe?.ar == true ? 1.0 / 60 : 0.05 }
  private var stereoProbe: StereoProbe? {
    didSet {
      if stereoProbe?.ar == true || oldValue?.ar == true {
        motion.deviceMotionUpdateInterval = motionInterval
      }
    }
  }

  func checkStereoHandoff(_ done: @escaping (Result<StereoProbe.Sample, Error>) -> Void) {
    checkHandoff(ar: false, done)
  }

  func checkARHandoff(_ done: @escaping (Result<StereoProbe.Sample, Error>) -> Void) {
    checkHandoff(ar: true, done)
  }

  private func checkHandoff(ar: Bool, _ done: @escaping (Result<StereoProbe.Sample, Error>) -> Void) {
    queue.async { [weak self] in
      guard let self else { return }
      let probe = StereoProbe(ar: ar, done: done)
      self.stereoProbe = probe
      self.applyExposureLimit()
      self.queue.asyncAfter(deadline: .now() + 5) { [weak self, weak probe] in
        guard let self, let probe, self.stereoProbe === probe else { return }
        self.stereoProbe = nil
        self.applyExposureLimit()
        done(.failure(Issue("Main camera timed out. Retry the check.")))
      }
    }
  }

  /// A replacement lock has its own evidence window. Only the capture queue
  /// mutates cadence. A gap starts a new window, never a splice of two runs.
  final class BallProbe {
    let seed: Pixel
    let report: (BallProbeReading) -> Void
    var cadence = StereoCadence()

    init(_ seed: Pixel, report: @escaping (BallProbeReading) -> Void) {
      self.seed = seed
      self.report = report
    }

    func append(_ time: Double) {
      if let last = cadence.last, !(time > last && time - last < 0.009) {
        cadence = StereoCadence()
      }
      cadence.append(time)
    }
  }
  private var ballProbe: BallProbe?

  func setBallProbe(at center: Pixel?, report: @escaping (BallProbeReading) -> Void) {
    queue.async {
      self.ballProbe = center.map { BallProbe($0, report: report) }
    }
  }

  private var portraitPreview: ((CVPixelBuffer, Double) -> Void)?

  // The displayed preview runs too slowly for the capture trigger's stability
  // checks. Scan the sensor stream and publish only changes in ball visibility.
  func setPortraitPreview(
    _ trigger: PortraitTrigger?, show: @escaping (PortraitTrigger.Preview) -> Void
  ) {
    queue.async {
      guard let trigger else {
        self.portraitPreview = nil
        return
      }
      var last = PortraitTrigger.Preview.searching
      self.portraitPreview = { pixel, time in
        let next = trigger.preview(pixel, at: time)
        guard next != last else { return }
        last = next
        DispatchQueue.main.async { show(next) }
      }
    }
  }

  func setPortraitMonitor(
    _ monitor: PortraitMonitor?, sound: Bool = false, soundFailed: @escaping () -> Void = {}
  ) {
    queue.async {
      self.portrait?.stop()
      self.portrait = monitor
      guard let monitor, sound else { return }
      do {
        let mic = ImpactSound()
        let cameraQueue = self.queue
        try mic.start { [weak camera = self, weak monitor] stamp in
          cameraQueue.async { [weak camera, weak monitor] in
            // A remote microphone has unknown position and transport delay.
            guard let camera, let monitor, camera.portrait === monitor,
              AVAudioSession.sharedInstance().currentRoute.inputs.first?.portType == .builtInMic,
              let clock = camera.session.synchronizationClock
            else { return }
            monitor.observeSound(CMClockGetHostTimeClock().convertTime(stamp, to: clock).seconds)
          }
        }
        monitor.sound = mic
      } catch {
        DispatchQueue.main.async { soundFailed() }
      }
    }
  }

  private var watch: Watch?
  private var sweep: SensorSweep?
  func setSweep(_ active: Bool, report: ((SensorSweep) -> Void)? = nil) {
    queue.async {
      let result = self.sweep
      self.sweep = active ? SensorSweep() : nil
      if let result, let report { DispatchQueue.main.async { report(result) } }
    }
  }
  typealias Swing = (
    frames: [CMSampleBuffer], placement: Calibration, capture: CaptureInfo?, source: CaptureSource,
    triggerTime: Double?, club: String
  )

  /// One per watch. The sensor sees impact before its status reaches the UI.
  /// Hold edits accepted during that last frame until the shot has its club.
  final class ClubEdits {
    private let lock = NSLock()
    private var capturing = false
    private var pending: (club: String, tee: Double, reacquire: Bool)?

    var locked: Bool { lock.withLock { capturing } }

    func request(_ club: String, tee: Double, reacquire: Bool) -> Bool {
      lock.withLock {
        guard !capturing else { return false }
        pending = (club, tee, reacquire || pending?.reacquire == true)
        return true
      }
    }

    func setCapturing(_ value: Bool) { lock.withLock { capturing = value } }

    func take() -> (club: String, tee: Double, reacquire: Bool)? {
      lock.withLock {
        guard !capturing, let change = pending else { return nil }
        pending = nil
        return change
      }
    }
  }

  // The trigger waits for video after contact. Match the event to the motion
  // clock, not to the frame that finally releases the clip. At 20 Hz the
  // same sensor reading typically appears on a dozen camera callbacks.
  struct TrailGravity {
    private var samples = [(time: Double, up: V3)]()

    mutating func observe(frame: Double, motion: Double?, up: V3) {
      guard let motion, motion.isFinite, motion >= 0, abs(motion - frame) <= 0.12,
        motion > (samples.last?.time ?? -.infinity), abs(simd_length(up) - 1) < 0.025
      else { return }
      if samples.count == 24 { samples.removeFirst() }
      samples.append((motion, simd_normalize(up)))
    }

    func placement(for event: ImpactCandidate, capture: CaptureInfo?) -> Calibration {
      var placement = event.placement
      guard let capture, !capture.demo, capture.fps == 240, !event.source.reviewOnly,
        placement.foam == nil, placement.study?.enabled != true,
        let nearest = samples.min(by: { abs($0.time - event.time) < abs($1.time - event.time) }),
        abs(nearest.time - event.time) <= 0.05
      else { return placement }
      placement.up = nearest.up
      return placement
    }
  }

  private final class Watch {
    var club: String
    let edits: ClubEdits
    var gravity = TrailGravity()
    var impactInfo: CaptureInfo?
    var pulse = ImpactPulse()
    var recovery = ImpactRecovery()
    var review = TrailReview()
    let temporal: RTXLiveCue?
    var sound: ImpactSound?
    var soundTime: Double?
    let log: CaptureLog
    let evidence: MissEvidence
    var lastFrame: Double?
    var lastReport = -Double.infinity
    var late = 0
    var gaps = 0
    var maxGap = 0.0

    private var lastScanReport = -Double.infinity

    // Keep a small diagnostic trail for a watch that never arms. The age of
    // the image at handoff matters because the gate rejects stale placements.
    func scan(_ points: [Pixel], at time: Double) {
      tracker.scan(points, at: time)
      review.scan(points, in: tracker.zone, at: time)
      guard time - lastScanReport >= 2 else { return }
      lastScanReport = time
      let status: String
      if let placed = tracker.placement {
        status = "placed (\(Int(placed.ball.x)), \(Int(placed.ball.y)))"
      } else if let point = tracker.zone.candidate(points) {
        let reason = tracker.setup.placed(at: point) == nil ? "outside calibration" : "checking stability"
        status = "\(reason) (\(Int(point.x)), \(Int(point.y)))"
      } else {
        status = points.isEmpty ? "no candidates" : "outside zone"
      }
      log.record("placement scan age ms", frame: time,
        value: lastFrame.map { 1000 * max(0, $0 - time) }, reason: status)
    }

    func recordTiming(_ time: Double, rate: Int) {
      if let last = lastFrame, time - last > 1.5 / Double(rate) {
        gaps += 1
        maxGap = max(maxGap, time - last)
        if time - last > 0.04 { log.record("stall", frame: time, value: time - last) }
      }
      lastFrame = time
      if time - lastReport >= 5 {
        lastReport = time
        log.record("clock sync", frame: time)
        log.record("camera drops", frame: time, value: Double(late))
        log.record("encoder drops", frame: time, value: Double(buffer.droppedFrames))
        log.record("frame gaps", frame: time, value: Double(gaps))
        log.record("largest gap", frame: time, value: maxGap)
        log.record(
          "thermal", frame: time, value: Double(ProcessInfo.processInfo.thermalState.rawValue))
      }
    }

    deinit {
      if let lastFrame { evidence.check(at: lastFrame, buffer: buffer, stopping: true) }
      log.record("watch stopped", frame: lastFrame)
    }
    var lastReset = -Double.infinity
    var tracker: PlacementTracker
    let up: V3
    let buffer: ImpactBuffer
    let status: (SwingTrigger.Event) -> Void
    let done: (Result<Swing, Error>) -> Void
    var event = SwingTrigger.Event.waiting
    init(
      setup: Calibration, zone: PlacementZone, club: String, edits: ClubEdits,
      buffer: ImpactBuffer, log: CaptureLog,
      status: @escaping (SwingTrigger.Event) -> Void,
      done: @escaping (Result<Swing, Error>) -> Void
    ) {
      self.club = club
      self.edits = edits
      self.temporal = setup.foam == nil ? RTXPack.temporalDirectory.flatMap { directory in
        try? RTXLiveCue(model: RTXTrigger(directory: directory, view: "trail"))
      } : nil
      self.tracker = PlacementTracker(zone: zone, setup: setup)
      self.up = setup.up
      self.buffer = buffer
      self.log = log
      self.evidence = MissEvidence(zone: zone, log: log)
      self.status = status
      self.done = done
    }
  }

  func monitor(
    _ setup: Calibration, zone: PlacementZone, club: String, edits: ClubEdits, sound: Bool, log: CaptureLog,
    soundFailed: @escaping () -> Void, status: @escaping (SwingTrigger.Event) -> Void,
    done: @escaping (Result<Swing, Error>) -> Void
  ) {
    queue.async {
      do {
        guard self.scanPreview, self.session.isRunning, let format = self.config,
          self.recording == nil
        else {
          throw Issue("Camera interrupted. Check setup.")
        }
        let watch = Watch(
          setup: setup, zone: zone, club: club, edits: edits, buffer: try ImpactBuffer(format: format), log: log,
          status: status, done: done)
        self.watch = watch
        log.record("watch started", value: Double(format.fps))
        log.record("club", value: setup.tee * 1000, reason: club)
        log.record("zone x", value: zone.center.x)
        log.record("zone y", value: zone.center.y)
        log.record("lens height cm", value: setup.height * 100,
          reason: setup.foam?.summary ?? setup.ballName)
        log.record("focal px", value: setup.focal,
          reason: "up \(setup.up.x), \(setup.up.y), \(setup.up.z)")
        if let start = setup.matStart {
          log.record(setup.screenEdge == true ? "screen edge" : "mat edge",
            reason: "\(start.x), \(start.y) to \(setup.target.x), \(setup.target.y)")
        }
        if sound {
          do {
            let mic = ImpactSound()
            let cameraQueue = self.queue
            try mic.start { [weak camera = self, weak watch] stamp in
              cameraQueue.async { [weak camera, weak watch] in
                guard let self = camera, let watch, self.watch === watch,
                  let clock = self.session.synchronizationClock
                else { return }
                let time = CMClockGetHostTimeClock().convertTime(stamp, to: clock).seconds
                watch.soundTime = time
                log.record("sound", frame: time)
              }
            }
            watch.sound = mic
          } catch {
            log.record("sound unavailable")
            DispatchQueue.main.async { soundFailed() }
          }
        }
      } catch { DispatchQueue.main.async { done(.failure(error)) } }
    }
  }

  private func applyClubEdit(_ watch: Watch) {
    guard let edit = watch.edits.take(), edit.reacquire || edit.club != watch.club else { return }
    watch.club = edit.club
    watch.log.record("club", frame: watch.lastFrame, value: edit.tee * 1000, reason: edit.club)
    // Never attribute an earlier motion peak to the new club. Preserve the
    // video buffer and keep the ball lock for edits on the same tee plane.
    watch.pulse = ImpactPulse()
    watch.review = TrailReview()
    watch.recovery.dismissMotion(through: watch.lastFrame ?? -.infinity, forgetAnchor: true)
    watch.temporal?.reset()
    watch.soundTime = nil
    guard edit.reacquire else { return }
    var setup = watch.tracker.setup
    setup.tee = edit.tee
    watch.tracker = PlacementTracker(zone: watch.tracker.zone, setup: setup)
    watch.impactInfo = nil
    watch.event = .waiting
    watch.lastReset = watch.lastFrame ?? -.infinity
    DispatchQueue.main.async { watch.status(.waiting) }
  }

  func pauseMonitoring() { queue.async { self.watch = nil } }

  func saveHistory(_ done: @escaping (Result<Swing, Error>) -> Void) {
    queue.async {
      let result = Result<Swing, Error> {
        guard let watch = self.watch else { throw Issue("No active video history.") }
        self.applyClubEdit(watch)
        return (
          try watch.buffer.drain(fullHistory: true),
          watch.recovery.anchor ?? watch.tracker.placement ?? watch.tracker.setup,
          self.config, .manual, nil, watch.club
        )
      }
      DispatchQueue.main.async { done(result) }
    }
  }

  func captureOutput(
    _ output: AVCaptureOutput, didDrop sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    watch?.late += 1
  }

  private func monitorFrame(_ pixel: CVPixelBuffer, _ pts: CMTime, _ up: V3, motionTime: Double?) {
    guard let watch else { return }
    applyClubEdit(watch)
    do {
      guard simd_distance(up, watch.up) <= 0.016 else {
        throw Issue("Phone moved. Realign the ball and target.")
      }
      let time = pts.seconds
      if let last = watch.lastFrame, time <= last || time - last > 0.10 {
        // No evidence spans a camera stall. Keep the encoded history, but
        // reacquire at this placement before accepting a new motion pulse.
        watch.tracker = PlacementTracker(zone: watch.tracker.zone, setup: watch.tracker.setup)
        watch.pulse = ImpactPulse()
        watch.recovery = ImpactRecovery()
        watch.review = TrailReview()
        watch.temporal?.reset()
        watch.impactInfo = nil
        watch.gravity = TrailGravity()
        watch.lastReset = time
      }
      watch.gravity.observe(frame: time, motion: motionTime, up: up)
      watch.recordTiming(time, rate: rate)
      if let peak = watch.evidence.observe(pixel, at: time),
        watch.tracker.setup.foam == nil, watch.tracker.setup.study?.enabled != true {
        watch.review.motion(at: peak)
      }
      try watch.buffer.append(pixel, time: pts)
      let event = watch.tracker.observe(pixel, at: time)
      if event != watch.event { watch.edits.setCapturing(event == .impact) }
      watch.evidence.transition(from: watch.event, to: event, at: time)
      if event == .armed, let placement = watch.tracker.placement {
        // Three returning frames cancel a cover immediately. Even if a
        // practice pass never hid the center, a later positive scan vetoes
        // earlier peaks. Leave 50 ms for motion leading into a real strike.
        let through = watch.event == .impact ? time : watch.tracker.verifiedAt - 0.05
        watch.recovery.dismissMotion(through: through)
        watch.recovery.confirm(placement, at: time)
      } else if event == .waiting && watch.event == .impact {
        watch.recovery.dismissMotion(through: time, forgetAnchor: true)
      } else if event == .impact, let departure = watch.tracker.departure {
        // An early club-cover peak must not occupy the backup slot after
        // the moving ball has shifted the estimated contact time.
        watch.recovery.dismissMotion(through: departure - 0.09)
      }
      if let anchor = watch.recovery.position(at: time),
        let (peak, source) = watch.pulse.observe(
          pixel, at: anchor.ball, time: time, fps: rate, sound: watch.soundTime)
      {
        watch.recovery.propose(.init(time: peak, placement: anchor, source: source))
      }
      if let cue = watch.temporal, rate == 240, event != .waiting,
        let placement = watch.tracker.placement
      {
        let ball = placement.ball
        let alert = cue.observe(at: time, x: ball.x, y: ball.y) {
          RTXCrop.rgb(pixel, anchor: ball, view: "trail")
        }
        if alert {
          watch.log.record("Trail temporal cue", frame: time)
          // Proposing a peak also arms the driver pulse gate. Keep the
          // independent short pulse requirement on teed driver shots.
          if watch.club != "Driver", let anchor = watch.recovery.position(at: time) {
            watch.recovery.propose(.init(time: time, placement: anchor, source: .motion))
          }
        }
      } else {
        watch.temporal?.reset()
      }
      var primary: ImpactCandidate?
      if event == .complete, let placement = watch.tracker.placement,
        let departure = watch.tracker.departure
      {
        if !watch.recovery.allowsDeparture(
          departure, club: watch.club, foam: placement.foam != nil, fps: rate)
        {
          // Keep the evidence without filling the analysis queue or starting
          // a duplicate timeout. A downswing can still trigger at the old tee.
          watch.evidence.unconfirmedDriver(at: departure)
        } else {
          let hint = watch.temporal?.confirmedHint(departure: departure) ?? departure
          primary = .init(time: hint, placement: placement, source: .departure)
        }
      }
      let selected = watch.recovery.take(at: time, primary: primary, checking: event == .impact)
      if let selected {
        let end = selected.time + (selected.source == .departure ? 0.22 : 0.23)
        let frames = try watch.buffer.drain(endingAt: end)
        watch.review.captured(at: selected.time)
        watch.evidence.captured(at: selected.time)
        watch.log.record(
          selected.source.rawValue, frame: selected.time, value: Double(frames.count))
        let capture = watch.impactInfo ?? config
        let placement = watch.gravity.placement(for: selected, capture: capture)
        let club = watch.club
        DispatchQueue.main.async {
          watch.done(
            .success((frames, placement, capture, selected.source, selected.time, club)))
        }
      }
      // Reuse compressed frames without draining the encoder. An uncalibrated
      // sighting can only preserve video, never provide the next ball position.
      if let hint = watch.review.take(at: time) {
        if let frames = watch.buffer.evidence(around: hint) {
          let clip: Swing = (frames, watch.tracker.setup, config, .uncertain, hint, watch.club)
          watch.log.record("review video", frame: hint, value: Double(frames.count))
          DispatchQueue.main.async { watch.done(.success(clip)) }
        } else {
          watch.log.record("review video unavailable", frame: hint)
        }
      }
      watch.evidence.check(at: time, buffer: watch.buffer)
      // A backup clip may be a waggle. Never cancel the original departure
      // detector just because we decided to inspect an extra window.
      if event == .complete {
        // Keep the encoder/GOP history alive while the preceding clip is analyzed.
        // A fresh tracker must verify a stationary ball before another departure.
        watch.tracker = PlacementTracker(zone: watch.tracker.zone, setup: watch.tracker.setup)
        watch.temporal?.reset()
        watch.log.record("reacquiring placement", frame: time)
        watch.event = .waiting
        watch.impactInfo = nil
        watch.lastReset = pts.seconds
        DispatchQueue.main.async {
          watch.status(.waiting)
        }
      } else if event != watch.event {
        if event == .armed && watch.event == .impact {
          watch.log.record("ball returned", frame: time)
        } else if event == .waiting {
          watch.log.record(
            watch.event == .impact ? "impact rejected" : "placement lost", frame: time)
        } else {
          watch.log.record(String(describing: event), frame: time)
        }
        watch.impactInfo = event == .impact ? config : nil
        watch.event = event
        DispatchQueue.main.async { watch.status(event) }
      }
    } catch {
      watch.log.record("capture error", frame: pts.seconds, reason: error.localizedDescription)
      self.watch = nil
      DispatchQueue.main.async { watch.done(.failure(error)) }
    }
  }
  // Use monotonic uptime on both ends of the UI handoff. The capture
  // trigger uses sensor timestamps on its own queue.
  typealias PreviewScan = (points: [Pixel]?, began: TimeInterval)
  private var previewCallback:
    ((CGImage, V3, Double, PreviewScan, SurfaceMap.Samples?, CaptureInfo) -> Void)?
  private var failure: ((String) -> Void)?
  private var config: CaptureInfo? {
    guard let d = device else { return nil }
    let size = CMVideoFormatDescriptionGetDimensions(d.activeFormat.formatDescription)
    let offset = Double(d.exposureTargetOffset)
    var capture = CaptureInfo(
      fps: rate, width: Int(size.width), height: Int(size.height),
      exposure: d.exposureDuration.seconds, iso: Double(d.iso), camera: d.localizedName,
      demo: false,
      exposureLimit: exposureLimit, exposureOffset: offset.isFinite ? offset : nil
    )
    if leadRecording {
      let optics = MainCameraOptics.format(d)
      capture.leadOptics = optics.lead(format: optics, ultraWide: false, width: capture.width,
        height: capture.height, fps: rate, corrected: d.isGeometricDistortionCorrectionEnabled)
      capture.focusPosition = Double(d.lensPosition)
      capture.frameDuration = d.activeVideoMinFrameDuration.seconds
    }
    return capture
  }
  final class Recording {
    let writer: AVAssetWriter
    let input: AVAssetWriterInput
    let done: (String?) -> Void
    private(set) var first: CMTime?
    private let fps: Int
    private let progress: ((RecordingTiming) -> Void)?
    private(set) var timing = RecordingTiming()
    private var poses = RecordingPoses()

    func append(_ sample: CMSampleBuffer, up: V3 = .zero, motionTimestamp: Double? = nil) -> Bool {
      guard writer.status == .writing else { return false }
      let pts = sample.presentationTimeStamp
      guard pts.isNumeric else { return true }
      if first == nil {
        first = pts
        writer.startSession(atSourceTime: pts)
      }
      guard input.isReadyForMoreMediaData else { return true }
      guard input.append(sample) else { return false }
      if let progress, let first {
        let previous = Int(timing.seconds)
        timing.append(at: (pts - first).seconds, fps: fps)
        poses.observe(at: timing.seconds, up: up, motionTimestamp: motionTimestamp)
        if timing.frames == 1 || Int(timing.seconds) > previous {
          DispatchQueue.main.async { [timing] in progress(timing) }
        }
      }
      return true
    }

    func complete(_ error: String?) {
      var final = timing
      final.poseSamples = poses.samples
      DispatchQueue.main.async { [progress, final, done] in
        progress?(final)
        done(error)
      }
    }

    init(
      url: URL, format: CaptureInfo, mount: FullSwingMount = .landscape,
      progress: ((RecordingTiming) -> Void)? = nil, done: @escaping (String?) -> Void
    ) throws {
      self.done = done
      self.progress = progress
      fps = format.fps
      writer = try AVAssetWriter(outputURL: url, fileType: .mov)
      if progress != nil {
        // Write playable movie fragments periodically during long field sessions.
        writer.movieFragmentInterval = CMTime(seconds: 5, preferredTimescale: 600)
      }
      let props: [String: Any] = [
        AVVideoAverageBitRateKey: format.fps * 300000,
        AVVideoExpectedSourceFrameRateKey: format.fps, AVVideoAllowFrameReorderingKey: false,
      ]
      input = AVAssetWriterInput(
        mediaType: .video,
        outputSettings: [
          AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: format.width,
          AVVideoHeightKey: format.height, AVVideoCompressionPropertiesKey: props,
        ])
      input.expectsMediaDataInRealTime = true
      input.mediaTimeScale = 60000
      input.transform = mount.transform(height: format.height)
      guard writer.canAdd(input) else { throw Issue("This video format cannot be recorded.") }
      writer.add(input)
      guard writer.startWriting() else { throw writer.error ?? Issue("Cannot create video.") }
    }
  }

  func setExposureLimit(_ limit: ExposureLimit) {
    queue.async {
      guard self.watch == nil, self.recording == nil else { return }
      self.recordingExposure = limit
      self.applyExposureLimit()
    }
  }

  private func applyExposureLimit() {
    let limit = stereoProbe == nil ? recordingExposure : recordingExposure.setupLimit
    guard let d = device, d.isExposureModeSupported(.continuousAutoExposure) else { return }
    do { try d.lockForConfiguration() } catch { return }
    defer { d.unlockForConfiguration() }
    let duration = limit.duration(
      minimum: d.activeFormat.minExposureDuration, maximum: d.activeFormat.maxExposureDuration,
      frame: d.activeVideoMaxFrameDuration)
    d.exposureMode = .continuousAutoExposure
    d.activeMaxExposureDuration = duration
    exposureLimit = duration.isValid ? limit : .auto
  }

  func start(
    exposureLimit: ExposureLimit, scanPreview: Bool = true, stereoCheck: Bool = false,
    leadRecording: Bool = false,
    preview: @escaping (CGImage, V3, Double, PreviewScan, SurfaceMap.Samples?, CaptureInfo) -> Void,
    failed: @escaping (String) -> Void
  ) {
    queue.async {
      self.scanPreview = scanPreview
      self.previewCallback = preview
      self.failure = failed
      do {
        self.leadRecording = leadRecording
        if self.device == nil { try self.configure(stereoCheck: stereoCheck) }
        // Format and preset changes reset the auto-exposure ceiling.
        self.recordingExposure = exposureLimit
        self.applyExposureLimit()
        guard self.motion.isDeviceMotionAvailable else {
          throw Issue("Motion sensors unavailable.")
        }
        self.motion.deviceMotionUpdateInterval = self.motionInterval
        self.motion.startDeviceMotionUpdates()
        self.lastPreview = -1
        self.lastScan = -Double.infinity
        self.session.startRunning()
        if !self.session.isRunning {
          throw Issue("Camera did not start. Check device availability.")
        }
        if leadRecording, let device = self.device {
          do { try MainCameraOptics.verifyLead(device) }
          catch {
            self.session.stopRunning()
            self.motion.stopDeviceMotionUpdates()
            throw error
          }
        }
      } catch { DispatchQueue.main.async { failed(error.localizedDescription) } }
    }
  }
  func stop() {
    queue.async {
      self.watch = nil
      self.stereoProbe = nil
      self.portrait?.stop()
      self.portrait = nil
      self.portraitPreview = nil
      self.ballProbe = nil
      self.finish()
      self.session.stopRunning()
      self.motion.stopDeviceMotionUpdates()
    }
  }

  /// Queue after stop(). AR can change the shared lens format, so the next
  /// start must configure high-speed capture again, even if the lens is the same.
  func releaseForScan(_ ready: @escaping @MainActor @Sendable () -> Void) {
    queue.async {
      self.session.beginConfiguration()
      self.session.outputs.forEach { self.session.removeOutput($0) }
      self.session.inputs.forEach { self.session.removeInput($0) }
      self.device = nil
      self.session.commitConfiguration()
      DispatchQueue.main.async { ready() }
    }
  }

  private func configure(stereoCheck: Bool) throws {
    guard let d = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back)
    else { throw Issue("Rear wide camera unavailable. Try replay mode.") }
    let input = try AVCaptureDeviceInput(device: d)
    let output = AVCaptureVideoDataOutput()
    output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
    output.alwaysDiscardsLateVideoFrames = true
    output.setSampleBufferDelegate(self, queue: queue)
    let choices = d.formats.compactMap { f -> (AVCaptureDevice.Format, Int, Int32)? in
      let dim = CMVideoFormatDescriptionGetDimensions(f.formatDescription)
      if leadRecording {
        guard f.videoSupportedFrameRateRanges.contains(where: {
          MainCameraOptics.supportsLead(width: Int(dim.width), height: Int(dim.height),
            minimum: $0.minFrameRate, maximum: $0.maxFrameRate)
        }) else { return nil }
        return (f, LabConfiguration.lead.fps, dim.width)
      }
      guard dim.width * 9 == dim.height * 16, dim.width >= 1280, dim.width <= 1920,
        let fps = [240, 120].first(where: { v in
          f.videoSupportedFrameRateRanges.contains {
            $0.minFrameRate <= Double(v) && $0.maxFrameRate >= Double(v)
          }
        })
      else { return nil }
      return (f, fps, dim.width)
    }
    guard let choice = choices.max(by: { ($0.1, $0.2) < ($1.1, $1.2) }) else {
      if leadRecording { throw Issue(MainCameraOptics.leadRequirement) }
      throw Issue("No compatible 120 or 240 fps rear camera format.")
    }
    session.beginConfiguration()
    defer { session.commitConfiguration() }
    session.sessionPreset = .inputPriority
    guard session.canAddInput(input) else { throw Issue("Camera input unavailable.") }
    session.addInput(input)
    guard session.canAddOutput(output) else {
      session.removeInput(input)
      throw Issue("Video frames unavailable.")
    }
    session.addOutput(output)
    do {
      try d.lockForConfiguration()
      defer { d.unlockForConfiguration() }
      rate = choice.1
      d.activeFormat = choice.0
      if leadRecording {
        if #available(iOS 18, *), d.isAutoVideoFrameRateEnabled { d.isAutoVideoFrameRateEnabled = false }
        if d.isGeometricDistortionCorrectionSupported { d.isGeometricDistortionCorrectionEnabled = true }
        output.automaticallyConfiguresOutputBufferDimensions = false
        output.deliversPreviewSizedOutputBuffers = false
      }
      let interval = try leadRecording ? MainCameraOptics.leadDuration(choice.0)
        : CMTime(value: 1, timescale: CMTimeScale(rate))
      d.activeVideoMinFrameDuration = interval
      d.activeVideoMaxFrameDuration = interval
      d.videoZoomFactor = 1
      if let connection = output.connection(with: .video) {
        if connection.isVideoStabilizationSupported {
          connection.preferredVideoStabilizationMode = .off
        }
        if (rate == 240 || stereoCheck) && connection.isCameraIntrinsicMatrixDeliverySupported {
          connection.isCameraIntrinsicMatrixDeliveryEnabled = true
        }
        if connection.isVideoRotationAngleSupported(0) { connection.videoRotationAngle = 0 }
      }
      self.device = d
    } catch {
      session.removeInput(input)
      session.removeOutput(output)
      throw error
    }
  }

  func record(
    to url: URL, mount: FullSwingMount = .landscape,
    progress: ((RecordingTiming) -> Void)? = nil, done: @escaping (String?) -> Void
  ) {
    queue.async {
      guard let format = self.config, self.session.isRunning, self.recording == nil else {
        DispatchQueue.main.async { done("Camera is not ready.") }
        return
      }
      do {
        self.recording = try Recording(
          url: url, format: format, mount: mount, progress: progress, done: done)
      } catch {
        DispatchQueue.main.async { done(error.localizedDescription) }
      }
    }
  }
  func end() { queue.async { self.finish() } }
  private func finish() {
    guard let r = recording else { return }
    recording = nil
    guard r.first != nil, r.writer.status == .writing else {
      let message = r.writer.error?.localizedDescription ?? "No frames were written."
      if r.writer.status == .writing { r.writer.cancelWriting() }
      r.complete(message)
      return
    }
    r.input.markAsFinished()
    r.writer.finishWriting {
      let error =
        r.writer.status == .completed
        ? nil : r.writer.error?.localizedDescription ?? "Recording interrupted."
      r.complete(error)
    }
  }
  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    let pts = CMSampleBufferGetPresentationTimeStamp(sample)
    let deviceMotion = motion.deviceMotion
    let g = deviceMotion?.gravity
    let up = g.map { V3($0.y, -$0.x, $0.z) } ?? .zero
    if let probe = stereoProbe, let device,
      let result = probe.read(sample, device: device, connection: connection,
        rate: rate, up: up, motionTime: deviceMotion?.timestamp) {
      stereoProbe = nil
      applyExposureLimit()
      probe.done(result)
    }
    if let r = recording, !r.append(sample, up: up, motionTimestamp: deviceMotion?.timestamp) {
      finish()
    }
    guard let pixel = CMSampleBufferGetImageBuffer(sample) else { return }
    let setupPreview = !scanPreview && portrait == nil && sweep == nil && recording == nil
    if setupPreview {
      portraitPreview?(pixel, pts.seconds)
    }
    let sideSetup = scanPreview && watch == nil && recording == nil && sweep == nil
    let probe = (setupPreview || sideSetup) && stereoProbe == nil && rate == 240 ? ballProbe : nil
    probe?.append(pts.seconds)
    portrait?.observe(sample, pixel: pixel, up: up, info: config)
    sweep?.sample(pixel, at: pts.seconds)
    monitorFrame(pixel, pts, up, motionTime: deviceMotion?.timestamp)
    guard !previewing, pts.seconds - lastPreview > 0.078,
      let d = device, let info = config
    else { return }
    let activeWatch = watch
    let regulation = activeWatch.map { $0.tracker.setup.foam == nil }
    let driver = activeWatch?.club == "Driver" && regulation == true
    let compatible = !info.demo && info.fps == 240 && info.width == 1920 && info.height == 1080
      && activeWatch?.tracker.setup.study?.enabled != true
    let optics = MainCameraOptics.format(d).reading(sample, width: CVPixelBufferGetWidth(pixel))
    let f = optics.focal
    // Reacquire on the next preview while waiting. Once armed the fast
    // center check runs on every frame and the detector only verifies it.
    let interval = watch?.event == .waiting ? 0.078 : 0.15
    let scan = scanPreview && recording == nil && pts.seconds - lastScan >= interval
    // The portrait scanner runs separately at sensor cadence. Share the
    // throttled preview pass for its mat samples, without a second ball scan.
    let sampleMat = scan || (!scanPreview && recording == nil && sweep == nil
      && pts.seconds - lastScan >= 0.15)
    if sampleMat { lastScan = pts.seconds }
    previewing = true
    lastPreview = pts.seconds
    let began = ProcessInfo.processInfo.systemUptime
    let portraitFrame = !scanPreview
    let monitor = portrait
    let heightProbe = monitor?.heightProbe(up: up)
    let cadence = probe?.cadence
    let motionTime = deviceMotion?.timestamp
    previewQueue.async { [weak probe] in
      defer { self.queue.async { self.previewing = false } }
      let image = CIImage(cvPixelBuffer: pixel)
      let native = self.context.createCGImage(image, from: image.extent)
      // Share the native frame and the single-in-flight preview throttle.
      // Never fit a silhouette on the 240 fps callback queue.
      if let seed = probe?.seed, let cadence {
        let fresh = motionTime.map { abs($0 - pts.seconds) <= 0.12 } ?? false
        let frame = fresh ? native : nil
        var reading = portraitFrame
          ? BallProbeReading.measure(frame, at: seed, time: pts.seconds, up: up, focal: f * 2, cadence: cadence)
          : BallProbeReading.landscape(frame, at: seed, time: pts.seconds, up: up, focal: f * 2, cadence: cadence)
        reading.focalSource = optics.source
        DispatchQueue.main.async { [weak probe, reading] in probe?.report(reading) }
      }
      guard let frame = native else { return }
      if let (measure, id) = heightProbe, let monitor {
        let drop = measure(frame)
        self.queue.async {
          if self.portrait === monitor { monitor.acceptDrop(drop, lockID: id) }
        }
      }
      var suggestions: [Pixel]?
      if scan {
        do {
          let rtx = compatible && RTXPack.directory != nil
            && (regulation ?? (Session.liveProfile() == nil))
          var candidates = [Pixel]()
          if rtx {
            if self.omniFinder == nil { self.omniFinder = try? Detector(rtx: true) }
            candidates = (try? self.omniFinder?.teeCandidates(pixel, driver: driver)) ?? []
          }
          // A missed setup would prevent all later motion and trajectory checks.
          if candidates.isEmpty {
            if self.finder == nil { self.finder = try Detector() }
            candidates = try self.finder?.teeCandidates(pixel, driver: driver) ?? []
          }
          if let activeWatch {
            self.queue.async {
              if self.watch === activeWatch, pts.seconds > activeWatch.lastReset {
                activeWatch.scan(candidates, at: pts.seconds)
              }
            }
          }
          suggestions = candidates
        } catch {
          DispatchQueue.main.async { self.failure?(error.localizedDescription) }
        }
      }
      let marks: PreviewScan = (suggestions, began)
      let samples = sampleMat ? SurfaceMap.Samples(pixel) : nil
      DispatchQueue.main.async {
        self.previewCallback?(frame, up, f, marks, samples, info)
        ClubScanner.shared.offer(frame, orientation: portraitFrame ? .right : .up, capturedAt: began)
      }
    }
  }
}
