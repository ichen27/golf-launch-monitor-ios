import AVFoundation

/// A pair must support the same resolution and frame duration on *both* physical
/// devices. A supported device pair alone says nothing about high-speed formats.
struct LabCapturePlan {
  struct Format {
    let index, width, height: Int
    let minimum, maximum: Double
    let multiCam: Bool
  }

  let config: LabConfiguration
  let indices: [Int]

  static func available(_ formats: [LabLens: [Format]], paired: Bool) -> [Self] {
    var sets: [[LabLens]] = [[.main], [.ultraWide], [.telephoto]]
    if paired { sets.append([.main, .ultraWide]) }
    var plans = [Self]()
    for lenses in sets {
      for (width, height) in [(1920, 1080), (1280, 720)] {
        for rate in [240, 120, 60, 30] {
          let indices = lenses.compactMap { lens -> Int? in
            // Prefer the least demanding format that can deliver this exact rate.
            formats[lens]?.filter {
              if lenses == [.main] && height == 1080 && rate == 240 {
                return MainCameraOptics.supportsLead(width: $0.width, height: $0.height,
                  minimum: $0.minimum, maximum: $0.maximum)
              }
              return $0.width == width && $0.height == height && ($0.multiCam || lenses.count == 1)
                && $0.minimum <= Double(rate) && $0.maximum >= Double(rate)
            }.min { $0.maximum < $1.maximum }?.index
          }
          guard indices.count == lenses.count else { continue }
          let config = LabConfiguration(lenses: lenses, width: width, height: height, fps: rate)
          plans.append(Self(config: config, indices: indices))
        }
      }
    }
    return plans
  }
}

/// Configuration, notifications and sample delivery are serialized on the
/// recorder's queue. Preserve sensor orientation and the capture clock for each
/// stream. A dropped frame on one lens must never discard the other lens's frame.
final class CameraLabCapture: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  private let queue: DispatchQueue
  private var session: AVCaptureSession?
  private var observers = [NSObjectProtocol]()
  private var streams = [ObjectIdentifier: LabStream]()
  private var onSample: ((LabLens, CMSampleBuffer) -> Void)?
  private var onDrop: ((LabLens) -> Void)?
  private var onFailure: ((String) -> Void)?

  init(queue: DispatchQueue) {
    self.queue = queue
    super.init()
  }

  deinit {
    for token in observers { NotificationCenter.default.removeObserver(token) }
  }

  private static func inventory() -> (devices: [LabLens: AVCaptureDevice], plans: [LabCapturePlan]) {
    #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
      return ([:], [])
    #else
      let types: [(LabLens, AVCaptureDevice.DeviceType)] = [
        (.main, .builtInWideAngleCamera), (.ultraWide, .builtInUltraWideCamera),
        (.telephoto, .builtInTelephotoCamera),
      ]
      let search = AVCaptureDevice.DiscoverySession(
        deviceTypes: types.map { $0.1 }, mediaType: .video, position: .back)
      var devices = [LabLens: AVCaptureDevice]()
      var formats = [LabLens: [LabCapturePlan.Format]]()
      for (lens, type) in types {
        guard let device = search.devices.first(where: { $0.deviceType == type }) else { continue }
        devices[lens] = device
        for (index, format) in device.formats.enumerated() {
          let size = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
          for range in format.videoSupportedFrameRateRanges {
            formats[lens, default: []].append(.init(index: index, width: Int(size.width),
              height: Int(size.height), minimum: range.minFrameRate, maximum: range.maxFrameRate,
              multiCam: format.isMultiCamSupported))
          }
        }
      }
      var paired = false
      if AVCaptureMultiCamSession.isMultiCamSupported, let main = devices[.main],
        let ultra = devices[.ultraWide] {
        paired = search.supportedMultiCamDeviceSets.contains { $0.contains(main) && $0.contains(ultra) }
      }
      return (devices, LabCapturePlan.available(formats, paired: paired))
    #endif
  }

  static func options() -> [LabConfiguration] { inventory().plans.map { $0.config } }

  func open(_ config: LabConfiguration, limit: ExposureLimit, sample: @escaping (LabLens, CMSampleBuffer) -> Void,
    dropped: @escaping (LabLens) -> Void, failure: @escaping (String) -> Void) throws -> [LabStream] {
    dispatchPrecondition(condition: .onQueue(queue))
    close()
    let (devices, plans) = Self.inventory()
    guard let plan = plans.first(where: { $0.config == config }) else {
      throw Issue("This camera combination is unavailable. Choose another format.")
    }

    let dual = config.lenses.count == 2
    let capture: AVCaptureSession = dual ? AVCaptureMultiCamSession() : AVCaptureSession()
    session = capture
    onSample = sample
    onDrop = dropped
    onFailure = failure
    do {
      var results = [LabStream]()
      capture.beginConfiguration()
      do {
        defer { capture.commitConfiguration() }
        if !dual { capture.sessionPreset = .inputPriority }
        for (lens, index) in zip(config.lenses, plan.indices) {
          guard let device = devices[lens], device.formats.indices.contains(index)
          else { throw Issue("Rear camera disconnected.") }
          let stream = try connect(device, lens: lens, format: device.formats[index],
            config: config, limit: limit, to: capture)
          results.append(stream)
        }
      }
      guard capture.hardwareCost <= 1 else {
        throw Issue("This setup exceeds camera capacity. Lower the frame rate or resolution.")
      }
      for name in [AVCaptureSession.runtimeErrorNotification, AVCaptureSession.wasInterruptedNotification] {
        observers.append(NotificationCenter.default.addObserver(forName: name, object: capture, queue: nil) {
          [weak self, weak capture] notification in
          let error = notification.userInfo?[AVCaptureSessionErrorKey] as? NSError
          self?.fail(error?.localizedDescription ?? "Camera interrupted. Restart the preview.", for: capture)
        })
      }
      capture.startRunning()
      guard capture.isRunning, !capture.isInterrupted else {
        throw Issue("Camera could not start. Try a lower frame rate or another lens.")
      }
      // Some configurations can be renegotiated when the second input is
      // attached. Check both devices after commit, before publishing the setup.
      for lens in config.lenses {
        guard let device = devices[lens] else { throw Issue("Rear camera disconnected.") }
        if config == .lead { try MainCameraOptics.verifyLead(device) }
        let dimensions = CMVideoFormatDescriptionGetDimensions(device.activeFormat.formatDescription)
        let rate = Double(config.fps)
        guard Int(dimensions.width) == config.width, Int(dimensions.height) == config.height,
          abs(device.activeVideoMinFrameDuration.seconds * rate - 1) < 0.01,
          abs(device.activeVideoMaxFrameDuration.seconds * rate - 1) < 0.01
        else { throw Issue("The camera changed the requested frame rate or size. Choose another setting.") }
      }
      return results
    } catch {
      close()
      throw error
    }
  }

  private func connect(_ device: AVCaptureDevice, lens: LabLens, format: AVCaptureDevice.Format,
    config: LabConfiguration, limit: ExposureLimit, to session: AVCaptureSession) throws -> LabStream {
    let input = try AVCaptureDeviceInput(device: device)
    guard session.canAddInput(input) else { throw Issue("Cannot add that rear camera.") }
    session.addInputWithNoConnections(input)
    let interval = try config == .lead ? MainCameraOptics.leadDuration(format)
      : CMTime(value: 1, timescale: CMTimeScale(config.fps))
    try device.lockForConfiguration()
    do {
      defer { device.unlockForConfiguration() }
      device.activeFormat = format
      if #available(iOS 18, *), device.isAutoVideoFrameRateEnabled {
        device.isAutoVideoFrameRateEnabled = false
      }
      device.activeVideoMinFrameDuration = interval
      device.activeVideoMaxFrameDuration = interval
      device.videoZoomFactor = 1
      if device.isGeometricDistortionCorrectionSupported { device.isGeometricDistortionCorrectionEnabled = true }
      if device.isFocusModeSupported(.continuousAutoFocus) { device.focusMode = .continuousAutoFocus }
      if device.isExposureModeSupported(.continuousAutoExposure) {
        let cap = limit.duration(minimum: format.minExposureDuration,
          maximum: format.maxExposureDuration, frame: interval)
        guard limit == .auto || cap.isValid else { throw Issue("Try Auto for the shutter limit.") }
        device.exposureMode = .continuousAutoExposure
        device.activeMaxExposureDuration = cap
      } else if limit != .auto { throw Issue("This lens requires Auto for the shutter limit.") }
    }
    // The override must follow addInput, which otherwise resets it. It lets the
    // multi-camera hardware budget reflect the requested rate for each input.
    if config.lenses.count == 2 { input.videoMinFrameDurationOverride = interval }
    let output = AVCaptureVideoDataOutput()
    guard session.canAddOutput(output),
      let port = input.ports(for: .video, sourceDeviceType: device.deviceType, sourceDevicePosition: .back).first
    else { throw Issue("Camera frames unavailable.") }
    session.addOutputWithNoConnections(output)
    let connection = AVCaptureConnection(inputPorts: [port], output: output)
    guard session.canAddConnection(connection) else { throw Issue("Cannot connect that camera format.") }
    session.addConnection(connection)
    if connection.isVideoStabilizationSupported { connection.preferredVideoStabilizationMode = .off }
    if connection.isVideoRotationAngleSupported(0) { connection.videoRotationAngle = 0 }
    if connection.isCameraIntrinsicMatrixDeliverySupported {
      connection.isCameraIntrinsicMatrixDeliveryEnabled = true
    }
    let types = [kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
    guard let pixelType = types.first(where: { output.availableVideoPixelFormatTypes.contains($0) })
    else { throw Issue("This camera format cannot supply 8-bit video.") }
    output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: pixelType]
    output.automaticallyConfiguresOutputBufferDimensions = false
    output.deliversPreviewSizedOutputBuffers = false
    output.alwaysDiscardsLateVideoFrames = true
    let fieldOfView = MainCameraOptics.format(device).fieldOfView
    guard fieldOfView > 0, fieldOfView < 180 else { throw Issue("Missing camera field of view.") }
    let stream = LabStream(lens: lens, width: config.width, height: config.height, fps: config.fps,
      fieldOfView: fieldOfView, distortionCorrection: device.isGeometricDistortionCorrectionEnabled,
      focusPositionAtOpen: Double(device.lensPosition), zoomFactor: Double(device.videoZoomFactor),
      frameDurationAtOpen: device.activeVideoMinFrameDuration.seconds)
    streams[ObjectIdentifier(output)] = stream
    output.setSampleBufferDelegate(self, queue: queue)
    return stream
  }

  private func fail(_ message: String, for capture: AVCaptureSession?) {
    // Never stop a session from inside the delegate or a notification, and
    // discard errors queued by an earlier configuration.
    queue.async { [weak self, weak capture] in
      guard let self, let capture, capture === self.session else { return }
      let notify = self.onFailure
      self.close()
      notify?(message)
    }
  }

  func close() {
    dispatchPrecondition(condition: .onQueue(queue))
    guard let capture = session else { return }
    session = nil
    streams.removeAll()
    onSample = nil
    onDrop = nil
    onFailure = nil
    for token in observers { NotificationCenter.default.removeObserver(token) }
    observers.removeAll()
    for case let output as AVCaptureVideoDataOutput in capture.outputs {
      output.setSampleBufferDelegate(nil, queue: nil)
    }
    capture.stopRunning()
    capture.beginConfiguration()
    for output in capture.outputs { capture.removeOutput(output) }
    for input in capture.inputs { capture.removeInput(input) }
    capture.commitConfiguration()
  }

  func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection) {
    guard let stream = streams[ObjectIdentifier(output)] else { return }
    guard let image = sample.imageBuffer, sample.presentationTimeStamp.isNumeric,
      CVPixelBufferGetWidth(image) == stream.width, CVPixelBufferGetHeight(image) == stream.height,
      connection.activeVideoStabilizationMode == .off, connection.videoRotationAngle == 0
    else {
      fail("The camera changed format. Restart the preview.", for: session)
      return
    }
    onSample?(stream.lens, sample)
  }

  func captureOutput(_ output: AVCaptureOutput, didDrop sample: CMSampleBuffer,
    from connection: AVCaptureConnection) {
    if let stream = streams[ObjectIdentifier(output)] { onDrop?(stream.lens) }
  }
}
