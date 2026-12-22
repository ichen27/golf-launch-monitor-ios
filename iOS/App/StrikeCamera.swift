import AVFoundation
import Accelerate
import CoreImage
import CoreMotion

/// Strike uses the unrotated rear sensor. The preview, tap coordinates and
/// tracker all cover the same uncropped 16:9 field with the phone's top at left.
final class StrikeCamera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  /// Synchronous on the capture queue. Luma and chroma are borrowed for this
  /// call only. Geometry follows PTS in seconds, then horizontal FOV, downward
  /// tilt from horizontal and signed roll, all in degrees.
  var onFrame:
    ((UnsafePointer<UInt8>, Int, Int, Int, Double, Double, Double, Double, Double, StrikeProcessor.Chroma, Bool) -> Void)?
  var onPreview: ((CGImage, Double) -> Void)?
  var onStatus: ((String) -> Void)?
  var onRate: ((Int, Bool) -> Void)?
  var onHistoryError: ((String) -> Void)?
  var onStereoExpired: ((StereoCalibration) -> Void)?

  private let closeMode: Bool
  private let queue = DispatchQueue(label: "dimple.strike.capture", qos: .userInitiated)
  private let render = DispatchQueue(label: "dimple.strike.preview")
  private let previewSlot = DispatchSemaphore(value: 1)
  private lazy var context = CIContext(options: [.cacheIntermediates: false])
  private let motion = CMMotionManager()
  private var requested: UUID?  // Main queue, including while permission is pending.
  private var running: UUID?  // Capture queue, as is all state below.
  private var session: AVCaptureSession?
  private var lens: AVCaptureDevice?
  private var videoOutput: AVCaptureVideoDataOutput?
  private var observers: [NSObjectProtocol] = []
  private var foamExposure = false
  private var formatOptics: MainCameraOptics?
  private var ultraWide = false
  private var corrected = false
  private(set) var leadOptics: LeadOptics?
  private(set) var deviceISO = 0.0
  private(set) var exposureOffset = 0.0
  private var lastPreview = -Double.infinity
  private var luma = [UInt8](repeating: 0, count: 960 * 540)
  private var scratch = [UInt8]()
  private var scratchWidth = 0
  private var history: PortraitBuffer?
  private var historyEnabled = false
  private var rate = 0
  private var dimensions: (width: Int, height: Int)?
  private var historyFOV = 0.0
  private var scan: MatScanSnapshot?
  private var stereoProbe: StereoProbe?
  private var stereo: StereoCalibration?
  private var ballProbe: Camera.BallProbe?

  func setBallProbe(at center: Pixel?, report: @escaping (BallProbeReading) -> Void) {
    queue.async {
      self.ballProbe = center.map { Camera.BallProbe($0, report: report) }
    }
  }

  init(close: Bool = false) {
    closeMode = close
    super.init()
  }

  func setScan(_ value: MatScanSnapshot?) {
    queue.async {
      self.scan = value?.position == (self.closeMode ? .trail : .lead) ? value : nil
    }
  }

  func releaseForScan(_ ready: @escaping () -> Void) {
    requested = nil
    queue.async {
      self.close()
      DispatchQueue.main.async { ready() }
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
      // Permission may resolve before or after this block. Both paths
      // configure the same setup shutter before processing probe frames.
      if let device = self.lens, let id = self.running {
        do { try self.limitExposure(device) }
        catch { self.fail(error.localizedDescription, id: id); return }
      }
      self.queue.asyncAfter(deadline: .now() + 5) { [weak self, weak probe] in
        guard let self, let probe, self.stereoProbe === probe else { return }
        self.finishHandoff(probe, .failure(Issue("Main camera timed out. Retry the check.")))
      }
    }
  }

  private func finishHandoff(_ probe: StereoProbe, _ result: Result<StereoProbe.Sample, Error>) {
    guard stereoProbe === probe else { return }
    stereoProbe = nil
    if let lens, let running {
      do { try limitExposure(lens) }
      catch {
        fail(error.localizedDescription, id: running)
        probe.done(.failure(error))
        return
      }
    }
    probe.done(result)
  }

  func setStereo(_ value: StereoCalibration?) {
    queue.async { self.stereo = value }
  }

  /// Called inside onFrame, before returning the borrowed image planes.
  var currentStereo: StereoCalibration? {
    dispatchPrecondition(condition: .onQueue(queue))
    return stereo
  }

  /// Use the native video dimensions and rate, never the reduced tracker grid.
  /// Reject a moved mount on the sensor queue before the next lock or save.
  private func validateStereo(up: V3, width: Int, height: Int, id: UUID) {
    guard let active = stereo, active.heightMeters != nil else { return }
    var current = active.snapshot(up: up, fps: rate, width: width, height: height)
    if let setup = active.trial.ballSetup?.leadOptics {
      if leadOptics.map({ setup.sameMount(as: $0) }) != true {
        current.invalidate("Ultra Wide framing changed. Repeat ball setup.")
      }
    } else if ultraWide {
      current.invalidate("Camera changed. Repeat ball setup on 0.5×.")
    }
    stereo = current
    guard current.heightMeters == nil else { return }
    DispatchQueue.main.async {
      if self.requested == id { self.onStereoExpired?(current) }
    }
  }

  // Freeze each burst's evidence before its asynchronous analysis starts.
  // The motion reading for a later frame must not replace the one at impact.
  func scanFeatures(up: V3) -> [String: Double]? {
    dispatchPrecondition(condition: .onQueue(queue))
    return scan?.features(up: up)
  }

  /// Call start and stop on the main queue. Permission can return after the
  /// player has left the view or chosen a different camera mode.
  func start(preferUltraWide: Bool = false) {
    guard requested == nil else { return }
    let id = UUID()
    requested = id
    AVCaptureDevice.requestAccess(for: .video) { [weak self] allowed in
      DispatchQueue.main.async {
        guard let self, self.requested == id else { return }
        guard allowed else {
          self.requested = nil
          self.onStatus?("Allow camera access in Settings to use this position.")
          return
        }
        self.queue.async { self.open(id, preferUltraWide: preferUltraWide) }
      }
    }
  }

  func stop() {
    requested = nil
    queue.async { self.close() }
  }

  // The high-speed tracker always operates on its original luma path. Only
  // an active session may allocate the separate compressed video history.
  func setHistoryEnabled(_ enabled: Bool) {
    queue.async {
      self.historyEnabled = enabled
      if self.ultraWide, let device = self.lens, let id = self.running {
        do { try self.limitExposure(device) }
        catch { self.fail(error.localizedDescription, id: id); return }
      }
      if enabled {
        self.startHistoryIfNeeded()
      } else {
        self.stopHistory()
      }
    }
  }

  private func startHistoryIfNeeded() {
    guard historyEnabled, history == nil, let id = running, rate > 0 else { return }
    do {
      history = try PortraitBuffer(fps: rate, mount: .landscape) { [weak self] message in
        self?.historyFailed(message, id: id)
      }
    } catch {
      historyFailed(error.localizedDescription, id: id)
    }
  }

  private func stopHistory() {
    historyEnabled = false
    history?.stop()
    history = nil
    dimensions = nil
    historyFOV = 0
  }

  private func historyFailed(_ message: String, id: UUID) {
    stopHistory()
    DispatchQueue.main.async {
      guard self.requested == id else { return }
      self.onHistoryError?(message)
    }
  }

  private var reviewSequence = 0

  func keepHistory(
    club: String, foam: PracticeBall?, golferID: UUID? = nil,
    placement: StrikeProcessor.Placement? = nil,
    completion: @escaping (Result<Double, Error>) -> Void
  ) {
    queue.async {
      self.storeHistory(club: club, foam: foam, golferID: golferID, review: nil,
        placement: placement, completion: completion)
    }
  }

  // This runs inside onFrame. Register the request on the sample queue before
  // a concurrent stop can drain the encoder. Never wait for the main thread.
  func keepReview(
    club: String, golferID: UUID?, session: UUID, lastSeen: Double, now: Double,
    placement: StrikeProcessor.Placement?, ball: StrikeSample?, forward: V3?,
    burstID: UUID? = nil,
    completion: @escaping (Result<Double, Error>) -> Void
  ) {
    dispatchPrecondition(condition: .onQueue(queue))
    reviewSequence += 1
    let review = FullSwingClip.Automatic(session: session, sequence: reviewSequence,
      detectedAt: Date().addingTimeInterval(lastSeen - now), reviewOnly: true)
    storeHistory(club: club, foam: nil, golferID: golferID, review: review, burstID: burstID,
      placement: placement, ball: ball, forward: forward, impact: lastSeen, completion: completion)
  }

  private func storeHistory(
    club: String, foam: PracticeBall?, golferID: UUID?, review: FullSwingClip.Automatic?,
    burstID: UUID? = nil,
    placement: StrikeProcessor.Placement?, ball: StrikeSample? = nil, forward: V3? = nil,
    impact: Double? = nil, completion: @escaping (Result<Double, Error>) -> Void
  ) {
    guard let history, let size = dimensions, let lens, historyFOV > 0, historyFOV < 180 else {
      DispatchQueue.main.async { completion(.failure(Issue("No active video history."))) }
      return
    }
    var info = CaptureInfo(
      fps: rate, width: size.width, height: size.height, exposure: lens.exposureDuration.seconds,
      iso: Double(lens.iso), camera: lens.localizedName, demo: false)
    info.leadOptics = leadOptics
    info.exposureOffset = exposureOffset
    let up = motion.deviceMotion.map { [$0.gravity.y, -$0.gravity.x, $0.gravity.z] } ?? []
    if up.count == 3 { info.groundScan = scanFeatures(up: V3(up)) }
    info.stereo = stereo?.snapshot(up: up.count == 3 ? V3(up) : .zero, fps: rate,
      width: size.width, height: size.height)
    if let ball, let placement {
      info.stereo = info.stereo?.withBall(pixel: Pixel(ball.x, ball.y),
        teeMeters: Double(placement.teeMM) / 1000, radiusMeters: radius, forward: forward)
    }
    let lensCM = info.stereo?.heightMeters.map { Int(($0 * 100).rounded()) } ?? placement?.lensCM
    let clip = FullSwingClip(
      id: burstID ?? UUID(), requestedAt: review?.detectedAt ?? Date(), club: club, mount: .landscape,
      capture: info, viewpoint: nil, lensCM: lensCM, teeMM: placement?.teeMM, alignment: nil,
      focalPixels: info.stereo?.focalPixels ?? Double(size.width) / (2 * tan(historyFOV * .pi / 360)),
      upRaw: up, configuredReadoutSeconds: nil, automatic: review, foam: foam,
      impactPosition: closeMode ? .trail : .lead, golferID: golferID)
    history.store(clip, impact: impact) { result in
      DispatchQueue.main.async { completion(result.map { $0.clock?.seconds.last ?? 0 }) }
    }
  }

  private func close() {
    scan = nil
    stereo = nil
    stereoProbe = nil
    ballProbe = nil
    stopHistory()
    rate = 0
    ultraWide = false
    corrected = false
    formatOptics = nil
    leadOptics = nil
    running = nil
    for observer in observers { NotificationCenter.default.removeObserver(observer) }
    observers.removeAll()
    videoOutput?.setSampleBufferDelegate(nil, queue: nil)
    videoOutput = nil
    session?.stopRunning()
    session = nil
    lens = nil
    motion.stopDeviceMotionUpdates()
  }

  private func fail(_ message: String, id: UUID) {
    guard running == id else { return }
    let probe = stereoProbe
    close()
    DispatchQueue.main.async {
      guard self.requested == id else { return }
      self.requested = nil
      self.onStatus?(message)
      probe?.done(.failure(Issue(message)))
    }
  }

  private func open(_ id: UUID, preferUltraWide: Bool) {
    running = id
    lastPreview = -.infinity
    do {
      guard motion.isDeviceMotionAvailable else { throw Issue("Motion sensors unavailable.") }
      let session = AVCaptureSession()
      self.session = session
      let (device, rate) = try configure(session, preferUltraWide: preferUltraWide)
      lens = device
      try limitExposure(device)
      for name in [
        AVCaptureSession.runtimeErrorNotification, AVCaptureSession.wasInterruptedNotification,
      ] {
        observers.append(
          NotificationCenter.default.addObserver(forName: name, object: session, queue: nil) {
            [weak self] _ in
            self?.queue.async { [weak self] in
              self?.fail("Camera interrupted. Reopen the camera to try again.", id: id)
            }
          })
      }
      motion.deviceMotionUpdateInterval = 1.0 / 60
      motion.startDeviceMotionUpdates()
      session.startRunning()
      guard session.isRunning else {
        throw Issue("Camera did not start. Check device availability.")
      }
      self.rate = rate
      let wide = ultraWide
      startHistoryIfNeeded()
      DispatchQueue.main.async {
        if self.requested == id { self.onRate?(rate, wide) }
      }
      queue.asyncAfter(deadline: .now() + 3) { [weak self] in
        guard let self, self.running == id else { return }
        if self.motion.deviceMotion == nil {
          self.fail("Motion data unavailable. Check motion access in Settings.", id: id)
        } else if !self.lastPreview.isFinite {
          self.fail("No usable camera frames. Reopen the camera to try again.", id: id)
        }
      }
    } catch {
      fail(error.localizedDescription, id: id)
    }
  }

  // Foam review can trade motion detail for a brighter stationary ball.
  // Regulation measurements depend on the original short exposure.
  static func exposureLimit(foam: Bool, setup: ExposureLimit? = nil, ultraWide: Bool = false) -> CMTime {
    if let ms = setup?.setupLimit.milliseconds { return CMTime(value: Int64(ms), timescale: 1000) }
    if ultraWide && !foam { return CMTime(value: 1, timescale: 2000) }
    return CMTime(value: 1, timescale: foam ? 1000 : 6000)
  }

  func setFoamExposure(_ foam: Bool) {
    queue.async {
      guard self.foamExposure != foam else { return }
      self.foamExposure = foam
      guard let device = self.lens, let id = self.running else { return }
      do { try self.limitExposure(device) }
      catch { self.fail(error.localizedDescription, id: id) }
    }
  }

  // Commit the format first. Changing it resets the auto-exposure ceiling.
  private func limitExposure(_ device: AVCaptureDevice) throws {
    let format = device.activeFormat
    let lower = format.minExposureDuration
    let upper = min(format.maxExposureDuration, device.activeVideoMaxFrameDuration)
    guard device.isExposureModeSupported(.continuousAutoExposure),
      lower.isNumeric, upper.isNumeric, lower > .zero, lower <= upper
    else { throw Issue("Short auto exposure unavailable on this camera.") }
    try device.lockForConfiguration()
    defer { device.unlockForConfiguration() }
    device.exposureMode = .continuousAutoExposure
    let setup: ExposureLimit? = stereoProbe != nil || (ultraWide && !historyEnabled) ? .saved() : nil
    let limit = Self.exposureLimit(foam: foamExposure, setup: setup, ultraWide: ultraWide)
    device.activeMaxExposureDuration = min(upper, max(limit, lower))
  }

  // A physical lens at its own 1× zoom. Never request 0.5 digital zoom,
  // use a virtual device, or reduce the frame rate to get the wider view.
  static func supportedUltraWide(width: Int, height: Int, minimum: Double, maximum: Double,
    fov: Double) -> Bool {
    width == 1920 && height == 1080 && minimum <= 240 && maximum >= 240 && (90...120).contains(fov)
  }

  private func configure(_ session: AVCaptureSession, preferUltraWide: Bool) throws -> (AVCaptureDevice, Int) {
    let wide = preferUltraWide && !closeMode && !foamExposure
      ? AVCaptureDevice.default(.builtInUltraWideCamera, for: .video, position: .back) : nil
    let supported = wide?.formats.contains { format in
      let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
      return format.videoSupportedFrameRateRanges.contains {
        Self.supportedUltraWide(width: Int(size.width), height: Int(size.height),
          minimum: $0.minFrameRate, maximum: $0.maxFrameRate, fov: Double(format.videoFieldOfView))
      }
    } ?? false
    guard let device = supported ? wide
      : AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back)
    else { throw Issue("Rear camera unavailable.") }
    ultraWide = device.deviceType == .builtInUltraWideCamera
    let supportedRates = closeMode ? [240] : [240, 120]
    let formats = device.formats.compactMap { format -> (AVCaptureDevice.Format, Int, Int32)? in
      let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
      if ultraWide && (size.width != 1920 || !(90...120).contains(format.videoFieldOfView)) { return nil }
      guard size.width * 9 == size.height * 16, (1280...1920).contains(size.width),
        let fps = supportedRates.first(where: { fps in
          format.videoSupportedFrameRateRanges.contains {
            $0.minFrameRate <= Double(fps) && $0.maxFrameRate >= Double(fps)
          }
        })
      else { return nil }
      return (format, fps, size.width)
    }
    guard let (format, rate, _) = formats.max(by: { ($0.1, $0.2) < ($1.1, $1.2) })
    else {
      if closeMode { throw Issue("Trail-side impact requires a 240 fps rear camera.") }
      throw Issue("This position requires a 120 or 240 fps rear camera.")
    }

    let input = try AVCaptureDeviceInput(device: device)
    let output = AVCaptureVideoDataOutput()
    session.beginConfiguration()
    defer { session.commitConfiguration() }
    session.sessionPreset = .inputPriority
    guard session.canAddInput(input) else { throw Issue("Camera input unavailable.") }
    session.addInput(input)
    guard session.canAddOutput(output) else { throw Issue("Video frames unavailable.") }
    session.addOutput(output)
    try device.lockForConfiguration()
    defer { device.unlockForConfiguration() }
    device.activeFormat = format
    device.videoZoomFactor = 1
    if ultraWide && device.isGeometricDistortionCorrectionSupported {
      device.isGeometricDistortionCorrectionEnabled = true
    }
    corrected = device.isGeometricDistortionCorrectionEnabled
    let interval = CMTime(value: 1, timescale: CMTimeScale(rate))
    device.activeVideoMinFrameDuration = interval
    device.activeVideoMaxFrameDuration = interval
    if device.isFocusModeSupported(.continuousAutoFocus) {
      device.focusMode = .continuousAutoFocus
    }
    let optics = MainCameraOptics.format(device)
    guard optics.focal.isFinite, optics.focal > 0 else { throw Issue("Missing camera field of view.") }
    formatOptics = optics

    // Avoid BGRA conversion on the 240 fps path. Only preview frames need color.
    let full = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    let video = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    guard
      let type = [full, video].first(where: { output.availableVideoPixelFormatTypes.contains($0) })
    else { throw Issue("No compatible camera luma format.") }
    output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: type]
    output.automaticallyConfiguresOutputBufferDimensions = false
    output.deliversPreviewSizedOutputBuffers = false
    output.alwaysDiscardsLateVideoFrames = true
    videoOutput = output
    output.setSampleBufferDelegate(self, queue: queue)
    guard let connection = output.connection(with: .video) else {
      throw Issue("No rear camera connection.")
    }
    if connection.isVideoStabilizationSupported {
      connection.preferredVideoStabilizationMode = .off
    }
    if connection.isVideoRotationAngleSupported(0) { connection.videoRotationAngle = 0 }
    if connection.isCameraIntrinsicMatrixDeliverySupported {
      connection.isCameraIntrinsicMatrixDeliveryEnabled = true
    }
    return (device, rate)
  }

  private func downsample(_ pixel: CVPixelBuffer) -> Bool {
    var source = vImage_Buffer(
      data: CVPixelBufferGetBaseAddressOfPlane(pixel, 0),
      height: vImagePixelCount(CVPixelBufferGetHeightOfPlane(pixel, 0)),
      width: vImagePixelCount(CVPixelBufferGetWidthOfPlane(pixel, 0)),
      rowBytes: CVPixelBufferGetBytesPerRowOfPlane(pixel, 0))
    guard source.data != nil, source.width * 9 == source.height * 16 else { return false }
    return luma.withUnsafeMutableBytes { pixels in
      var dest = vImage_Buffer(data: pixels.baseAddress, height: 540, width: 960, rowBytes: 960)
      if scratchWidth != source.width {
        let count = vImageScale_Planar8(&source, &dest, nil, vImage_Flags(kvImageGetTempBufferSize))
        guard count >= 0 else { return false }
        scratch = [UInt8](repeating: 0, count: max(1, count))
        scratchWidth = Int(source.width)
      }
      return scratch.withUnsafeMutableBytes { temp in
        vImageScale_Planar8(&source, &dest, temp.baseAddress, vImage_Flags(kvImageNoFlags))
          == kvImageNoError
      }
    }
  }

  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    guard let id = running, output === videoOutput,
      let pixel = CMSampleBufferGetImageBuffer(sample), CVPixelBufferGetPlaneCount(pixel) == 2
    else { return }
    let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    guard time.isFinite else { return }
    let width = CVPixelBufferGetWidth(pixel)
    guard let formatOptics else { return }
    let optics = formatOptics.reading(sample, width: width)
    let height = CVPixelBufferGetHeight(pixel)
    leadOptics = closeMode ? nil : optics.lead(format: formatOptics, ultraWide: ultraWide,
      width: width, height: height, fps: rate, corrected: corrected)
    if ultraWide, leadOptics?.validForUltraWide != true {
      fail("0.5× format changed. Retry the camera or switch to 1×.", id: id)
      return
    }
    let wideOptics = ultraWide ? leadOptics : nil
    let fov = wideOptics?.fieldOfView ?? optics.fieldOfView
    deviceISO = Double(lens?.iso ?? 0)
    exposureOffset = Double(lens?.exposureTargetOffset ?? 0)
    let deviceMotion = motion.deviceMotion
    let gravity = deviceMotion?.gravity
    let up = gravity.map { V3($0.y, -$0.x, $0.z) } ?? .zero
    if let probe = stereoProbe, let lens {
      if let result = probe.read(sample, device: lens, connection: connection,
        rate: rate, up: up, motionTime: deviceMotion?.timestamp) {
        finishHandoff(probe, result)
      }
      // Never feed stationary comparison frames into shot history or tracking.
      return
    }
    validateStereo(up: up, width: width, height: CVPixelBufferGetHeight(pixel), id: id)
    let probe = rate == 240 && width == 1920 && CVPixelBufferGetHeight(pixel) == 1080 ? ballProbe : nil
    probe?.append(time)
    if let history {
      dimensions = (width, CVPixelBufferGetHeight(pixel))
      historyFOV = fov
      history.append(sample)
    }
    if let gravity {
      if let scan, time - lastPreview >= 0.08,
        scan.features(up: V3(gravity.y, -gravity.x, gravity.z)) == nil {
        self.scan = nil
      }
      guard CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return }
      defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
      guard downsample(pixel),
        let bytes = CVPixelBufferGetBaseAddressOfPlane(pixel, 1)?.assumingMemoryBound(to: UInt8.self)
      else { return }
      let chroma = StrikeProcessor.Chroma(bytes: bytes,
        width: CVPixelBufferGetWidthOfPlane(pixel, 1), height: CVPixelBufferGetHeightOfPlane(pixel, 1),
        pitch: CVPixelBufferGetBytesPerRowOfPlane(pixel, 1))
      // Same raw axes as Camera's up vector (g.y, -g.x, g.z).
      let tilt = atan2(-gravity.z, hypot(gravity.x, gravity.y)) * 180 / .pi
      let roll = atan2(gravity.y, -gravity.x) * 180 / .pi
      luma.withUnsafeBufferPointer { bytes in
        if let base = bytes.baseAddress {
          let limited = CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
          onFrame?(base, 960, 540, 960, time, fov, tilt, roll,
            lens?.exposureDuration.seconds ?? 0, chroma, limited)
        }
      }
    }

    // At most one preview may be rendering or waiting for the main queue.
    guard time - lastPreview >= 0.08, previewSlot.wait(timeout: .now()) == .success else { return }
    lastPreview = time
    let began = ProcessInfo.processInfo.systemUptime
    let cadence = probe?.cadence
    let fresh = deviceMotion.map { abs($0.timestamp - time) <= 0.12 } ?? false
    render.async { [weak probe] in
      let scale = 960 / CGFloat(CVPixelBufferGetWidth(pixel))
      let native = CIImage(cvPixelBuffer: pixel)
      let image = native.transformed(by: .init(scaleX: scale, y: scale))
      if let seed = probe?.seed, let cadence {
        let full = fresh ? self.context.createCGImage(native, from: native.extent) : nil
        var reading = BallProbeReading.landscape(full, at: seed, time: time, up: up,
          focal: 2 * (wideOptics?.fx ?? optics.focal), cadence: cadence, leadOptics: wideOptics)
        reading.focalSource = wideOptics?.focalSource ?? optics.source
        DispatchQueue.main.async { [weak probe, reading] in
          if self.requested == id { probe?.report(reading) }
        }
      }
      let frame = self.context.createCGImage(
        image, from: CGRect(x: 0, y: 0, width: 960, height: 540))
      DispatchQueue.main.async {
        defer { self.previewSlot.signal() }
        guard self.requested == id else { return }
        guard let frame else {
          self.queue.async { self.fail("Camera preview unavailable. Reopen the camera.", id: id) }
          return
        }
        self.onPreview?(frame, began)
        ClubScanner.shared.offer(frame, orientation: .up, capturedAt: began)
      }
    }
  }
}
