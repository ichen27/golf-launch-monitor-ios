import AVFoundation
import CoreMotion
import simd

/// A short, stationary setup measurement. The Main and Ultra Wide cameras
/// are released before handing control back to high-speed recording.
final class StereoCapture: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  private let queue = DispatchQueue(label: "dimple.stereo.capture", qos: .userInitiated)
  private let motion = CMMotionManager()
  private var session: AVCaptureMultiCamSession?
  private var observers: [NSObjectProtocol] = []
  private var lenses: [AVCaptureDevice] = []
  private var outputs: [AVCaptureVideoDataOutput] = []
  private struct Sample {
    let buffer: CMSampleBuffer
    let usedStableExposure: Bool
  }
  private var horizontal = false
  private var exposure = [StereoExposureStability(), StereoExposureStability()]
  private var stable = [false, false]
  private var matcher = StereoPairMatcher<Sample>()
  private var pairs: [StereoPair] = []
  private var rotation = matrix_identity_double3x3
  private var translation = SIMD3<Double>.zero
  private var readyAt = Double.infinity
  private var lastMotion = -Double.infinity
  private var request: UUID?
  private var callback: ((Result<[StereoPair], Error>, StereoPairingStats) -> Void)?

  func start(horizontal: Bool, _ completion: @escaping (Result<[StereoPair], Error>, StereoPairingStats) -> Void) {
    queue.async {
      self.finish(.failure(CancellationError()))
      let id = UUID()
      self.request = id
      self.horizontal = horizontal
      if horizontal { self.matcher.stats.stableExposurePairs = 0 }
      self.callback = completion
      #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
        self.finish(.failure(Issue("Use an iPhone with Main and Ultra Wide rear cameras.")))
      #else
        guard AVCaptureMultiCamSession.isMultiCamSupported, self.motion.isDeviceMotionAvailable else {
          self.finish(.failure(Issue("This device cannot measure the mat with both rear cameras.")))
          return
        }
        AVCaptureDevice.requestAccess(for: .video) { granted in
          self.queue.async {
            guard self.request == id else { return }
            do {
              guard granted else { throw Issue("Allow camera access in Settings to check the mat.") }
              try self.open(id)
            } catch {
              self.finish(.failure(error))
            }
          }
        }
      #endif
    }
  }

  func cancel() {
    queue.async { self.finish(.failure(CancellationError())) }
  }

  private func finish(_ result: Result<[StereoPair], Error>) {
    guard let completion = callback else { return }
    request = nil
    callback = nil
    for token in observers { NotificationCenter.default.removeObserver(token) }
    observers.removeAll()
    for output in outputs { output.setSampleBufferDelegate(nil, queue: nil) }
    let stats = matcher.stats
    matcher = StereoPairMatcher()
    exposure = [StereoExposureStability(), StereoExposureStability()]
    stable = [false, false]
    pairs.removeAll()
    readyAt = .infinity
    lastMotion = -.infinity
    motion.stopDeviceMotionUpdates()
    if let session {
      session.stopRunning()
      session.beginConfiguration()
      for output in session.outputs { session.removeOutput(output) }
      for input in session.inputs { session.removeInput(input) }
      session.commitConfiguration()
    }
    session = nil
    lenses.removeAll()
    outputs.removeAll()
    DispatchQueue.main.async { completion(result, stats) }
  }

  private func open(_ id: UUID) throws {
    let discovery = AVCaptureDevice.DiscoverySession(
      deviceTypes: [.builtInWideAngleCamera, .builtInUltraWideCamera],
      mediaType: .video, position: .back)
    guard let main = discovery.devices.first(where: { $0.deviceType == .builtInWideAngleCamera }),
      let ultra = discovery.devices.first(where: { $0.deviceType == .builtInUltraWideCamera }),
      discovery.supportedMultiCamDeviceSets.contains(where: { $0.contains(main) && $0.contains(ultra) }),
      let data = AVCaptureDevice.extrinsicMatrix(from: main, to: ultra),
      data.count == MemoryLayout<simd_float4x3>.size
    else { throw Issue("The two rear cameras do not have a usable stereo calibration.") }

    // The factory transform is column-major, Main to Ultra Wide, in millimetres.
    let (x, y, z, t) = data.withUnsafeBytes { $0.loadUnaligned(as: simd_float4x3.self) }.columns
    rotation = simd_double3x3(SIMD3<Double>(x), SIMD3<Double>(y), SIMD3<Double>(z))
    translation = SIMD3<Double>(t) / 1000
    guard abs(simd_determinant(rotation) - 1) < 0.001,
      (0.001...0.1).contains(simd_length(translation))
    else { throw Issue("Invalid rear camera calibration.") }

    let session = AVCaptureMultiCamSession()
    self.session = session
    session.beginConfiguration()
    do {
      defer { session.commitConfiguration() }
      try connect(main, to: session)
      try connect(ultra, to: session)
    }
    // The 240 fps impact camera uses a short shutter ceiling. Let each
    // stationary lens meter at its own 30 fps default after committing the
    // new formats. StrikeCamera applies the shot ceiling again on handoff.
    if horizontal {
      for lens in lenses where lens.isExposureModeSupported(.continuousAutoExposure) {
        try lens.lockForConfiguration()
        defer { lens.unlockForConfiguration() }
        lens.exposureMode = .continuousAutoExposure
        lens.activeMaxExposureDuration = .invalid
      }
    }
    guard session.hardwareCost <= 1 else { throw Issue("The two cameras exceed the hardware budget.") }
    for name in [AVCaptureSession.runtimeErrorNotification, AVCaptureSession.wasInterruptedNotification] {
      observers.append(
        NotificationCenter.default.addObserver(forName: name, object: session, queue: nil) {
          [weak self] _ in
          self?.queue.async { [weak self] in
            guard let self, self.request == id else { return }
            self.finish(.failure(Issue("Camera interrupted. Try the mat check again.")))
          }
        })
    }
    motion.deviceMotionUpdateInterval = 1.0 / 60
    motion.startDeviceMotionUpdates()
    session.startRunning()
    guard session.isRunning, !session.isInterrupted else {
      throw Issue("Could not start both cameras. Close other camera apps and try again.")
    }
    readyAt = ProcessInfo.processInfo.systemUptime + 2.25
    queue.asyncAfter(deadline: .now() + 12) {
      guard self.request == id else { return }
      self.finish(.failure(Issue(self.matcher.stats.timeoutMessage)))
    }
  }

  private func connect(_ lens: AVCaptureDevice, to session: AVCaptureMultiCamSession) throws {
    let input = try AVCaptureDeviceInput(device: lens)
    let interval = CMTime(value: 1, timescale: 30)
    guard session.canAddInput(input), let format = lens.formats.first(where: { format in
      let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
      return format.isMultiCamSupported && size.width == 1920 && size.height == 1080
        && format.videoSupportedFrameRateRanges.contains { $0.minFrameRate <= 30 && $0.maxFrameRate == 30 }
    }) else { throw Issue("Both rear cameras need a compatible 1080p format.") }
    session.addInputWithNoConnections(input)
    try lens.lockForConfiguration()
    do {
      defer { lens.unlockForConfiguration() }
      lens.activeFormat = format
      if #available(iOS 18, *), lens.isAutoVideoFrameRateEnabled {
        lens.isAutoVideoFrameRateEnabled = false
      }
      lens.activeVideoMinFrameDuration = interval
      lens.activeVideoMaxFrameDuration = interval
      lens.videoZoomFactor = 1
      if lens.isGeometricDistortionCorrectionSupported { lens.isGeometricDistortionCorrectionEnabled = true }
      if lens.isFocusModeSupported(.continuousAutoFocus) { lens.focusMode = .continuousAutoFocus }
    }
    input.videoMinFrameDurationOverride = interval
    let output = AVCaptureVideoDataOutput()
    guard session.canAddOutput(output),
      let port = input.ports(for: .video, sourceDeviceType: lens.deviceType, sourceDevicePosition: .back).first
    else { throw Issue("Cannot receive both camera streams.") }
    session.addOutputWithNoConnections(output)
    let connection = AVCaptureConnection(inputPorts: [port], output: output)
    guard session.canAddConnection(connection) else { throw Issue("Unable to connect a rear camera.") }
    session.addConnection(connection)
    if connection.isVideoStabilizationSupported { connection.preferredVideoStabilizationMode = .off }
    if connection.isVideoRotationAngleSupported(0) { connection.videoRotationAngle = 0 }
    guard connection.isCameraIntrinsicMatrixDeliverySupported else {
      throw Issue("Camera calibration is unavailable in this format.")
    }
    connection.isCameraIntrinsicMatrixDeliveryEnabled = true
    let pixelType = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    guard output.availableVideoPixelFormatTypes.contains(pixelType) else {
      throw Issue("Unsupported stereo image format.")
    }
    output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: pixelType]
    output.automaticallyConfiguresOutputBufferDimensions = false
    output.deliversPreviewSizedOutputBuffers = false
    output.alwaysDiscardsLateVideoFrames = true
    output.setSampleBufferDelegate(self, queue: queue)
    lenses.append(lens)
    outputs.append(output)
  }

  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection
  ) {
    guard let id = request, let index = outputs.firstIndex(where: { $0 === output }),
      ProcessInfo.processInfo.systemUptime >= readyAt else { return }
    if index == 0 { matcher.stats.mainFrames += 1 } else { matcher.stats.ultraFrames += 1 }
    guard connection.activeVideoStabilizationMode == .off, connection.videoRotationAngle == 0 else {
      matcher.stats.formatRejects += 1
      matcher.clearPending()
      return
    }
    if lenses.contains(where: { $0.isAdjustingFocus }) {
      matcher.stats.focusWaits += 1
      matcher.clearPending()
      return
    }
    let adjusting = lenses.contains(where: { $0.isAdjustingExposure })
    let time = sample.presentationTimeStamp.seconds
    if horizontal {
      let lens = lenses[index]
      stable[index] = exposure[index].observe(
        time: time, duration: lens.exposureDuration.seconds, iso: Double(lens.iso))
    }
    // In low light continuous AE can stay flagged for the entire session.
    // Each lens must independently demonstrate a stable shutter and ISO.
    if adjusting && !(horizontal && stable[0] && stable[1]) {
      matcher.stats.exposureWaits += 1
      matcher.clearPending()
      return
    }
    guard let reading = motion.deviceMotion, reading.timestamp > lastMotion else {
      matcher.stats.motionWaits += 1
      matcher.clearPending()
      return
    }
    let g = reading.gravity
    // Motion gravity points down. Here camera +Y is down and +Z is forward.
    let up = SIMD3<Double>(g.y, g.x, g.z)
    guard abs(simd_length(up) - 1) < 0.02 else {
      matcher.stats.motionWaits += 1
      matcher.clearPending()
      return
    }
    let candidate = Sample(buffer: sample, usedStableExposure: adjusting)
    guard let match = matcher.offer(candidate, seconds: time, lens: index) else { return }
    guard let first = Self.frame(match.main.buffer), let second = Self.frame(match.ultra.buffer) else {
      matcher.stats.frameRejects += 1
      return
    }
    if match.main.usedStableExposure || match.ultra.usedStableExposure {
      matcher.stats.stableExposurePairs? += 1
    }
    matcher.stats.acceptedPairs += 1
    pairs.append(StereoPair(main: first, ultra: second, rotation: rotation,
      translation: translation, up: simd_normalize(up)))
    lastMotion = reading.timestamp
    readyAt = ProcessInfo.processInfo.systemUptime + 0.4
    if pairs.count == 3 {
      // Return from the delegate before draining the capture session.
      readyAt = .infinity
      queue.async {
        guard self.request == id else { return }
        self.finish(.success(self.pairs))
      }
    }
  }

  private static func frame(_ sample: CMSampleBuffer) -> StereoFrame? {
    guard let pixel = sample.imageBuffer, CVPixelBufferGetPlaneCount(pixel) > 0,
      let data = CMGetAttachment(sample, key: kCMSampleBufferAttachmentKey_CameraIntrinsicMatrix,
        attachmentModeOut: nil) as? Data, data.count == MemoryLayout<simd_float3x3>.size
    else { return nil }
    let k = data.withUnsafeBytes { $0.loadUnaligned(as: simd_float3x3.self) }
    let fx = Double(k[0].x), fy = Double(k[1].y), cx = Double(k[2].x), cy = Double(k[2].y)
    let width = CVPixelBufferGetWidthOfPlane(pixel, 0)
    let height = CVPixelBufferGetHeightOfPlane(pixel, 0)
    guard width == 1920, height == 1080, fx.isFinite, fy.isFinite, fx > 0, fy > 0,
      (0..<Double(width)).contains(cx), (0..<Double(height)).contains(cy),
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    let stride = CVPixelBufferGetBytesPerRowOfPlane(pixel, 0)
    guard let base = CVPixelBufferGetBaseAddressOfPlane(pixel, 0), stride >= width else { return nil }
    var luma = [UInt8](repeating: 0, count: width * height)
    luma.withUnsafeMutableBytes { storage in
      guard let dest = storage.baseAddress else { return }
      for row in 0..<height {
        dest.advanced(by: row * width).copyMemory(from: base.advanced(by: row * stride), byteCount: width)
      }
    }
    return StereoFrame(width: width, height: height, luma: luma, fx: fx, fy: fy,
      cx: cx, cy: cy, pts: sample.presentationTimeStamp.seconds)
  }
}
