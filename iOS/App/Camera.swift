import AVFoundation
import CoreMotion
import UIKit
import simd

final class Camera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
  private let session = AVCaptureSession()
  private let motion = CMMotionManager()
  private let queue = DispatchQueue(label: "swingscope.capture", qos: .userInitiated)
  private let previewQueue = DispatchQueue(label: "swingscope.preview")
  private let context = CIContext()
  private var finder: Detector?
  private var device: AVCaptureDevice?
  private var rate = 0
  private var previewing = false
  private var lastPreview = -1.0
  private var recording: Recording?
  private var watch: Watch?
  private final class Watch {
    let ball: Pixel
    let up: V3
    let buffer: ImpactBuffer
    let status: (SwingTrigger.Event) -> Void
    let done: (Result<[CMSampleBuffer], Error>) -> Void
    var verifiedAt = -Double.infinity
    var event = SwingTrigger.Event.waiting
    var gate = SwingTrigger()
    init(
      ball: Pixel, up: V3, buffer: ImpactBuffer, status: @escaping (SwingTrigger.Event) -> Void,
      done: @escaping (Result<[CMSampleBuffer], Error>) -> Void
    ) {
      self.ball = ball
      self.up = up
      self.buffer = buffer
      self.status = status
      self.done = done
    }
  }

  func monitor(
    _ setup: Calibration, status: @escaping (SwingTrigger.Event) -> Void,
    done: @escaping (Result<[CMSampleBuffer], Error>) -> Void
  ) {
    queue.async {
      do {
        guard self.session.isRunning, let format = self.config, self.recording == nil else {
          throw Issue("Camera interrupted. Check setup.")
        }
        self.watch = Watch(
          ball: setup.ball, up: setup.up, buffer: try ImpactBuffer(format: format),
          status: status, done: done)
      } catch { DispatchQueue.main.async { done(.failure(error)) } }
    }
  }
  func pauseMonitoring() { queue.async { self.watch = nil } }

  private func monitorFrame(_ pixel: CVPixelBuffer, _ pts: CMTime, _ up: V3) {
    guard let watch else { return }
    do {
      guard simd_distance(up, watch.up) <= 0.016 else {
        throw Issue("Phone moved. Realign the ball and target.")
      }
      try watch.buffer.append(pixel, time: pts)
      guard let color = SwingTrigger.teeColor(pixel, at: watch.ball) else {
        throw Issue("Cannot sample the ball. Check the alignment ring.")
      }
      let event = watch.gate.observe(
        color,
        at: pts.seconds, verified: pts.seconds - watch.verifiedAt < 0.85)
      if event == .complete {
        let frames = try watch.buffer.drain()
        self.watch = nil
        DispatchQueue.main.async { watch.done(.success(frames)) }
      } else if event != watch.event {
        watch.event = event
        DispatchQueue.main.async { watch.status(event) }
      }
    } catch {
      self.watch = nil
      DispatchQueue.main.async { watch.done(.failure(error)) }
    }
  }
  private var previewCallback: ((CGImage, V3, Double, Pixel?, CaptureInfo) -> Void)?
  private var failure: ((String) -> Void)?
  private var config: CaptureInfo? {
    guard let d = device else { return nil }
    let size = CMVideoFormatDescriptionGetDimensions(d.activeFormat.formatDescription)
    return CaptureInfo(
      fps: rate, width: Int(size.width), height: Int(size.height),
      exposure: d.exposureDuration.seconds, iso: Double(d.iso), camera: d.localizedName, demo: false
    )
  }
  final class Recording {
    let writer: AVAssetWriter
    let input: AVAssetWriterInput
    let done: (String?) -> Void
    var first: CMTime?
    init(url: URL, format: CaptureInfo, done: @escaping (String?) -> Void) throws {
      self.done = done
      writer = try AVAssetWriter(outputURL: url, fileType: .mov)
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
      guard writer.canAdd(input) else { throw Issue("This video format cannot be recorded.") }
      writer.add(input)
      guard writer.startWriting() else { throw writer.error ?? Issue("Cannot create video.") }
    }
  }

  func start(
    preview: @escaping (CGImage, V3, Double, Pixel?, CaptureInfo) -> Void,
    failed: @escaping (String) -> Void
  ) {
    queue.async {
      self.previewCallback = preview
      self.failure = failed
      do {
        if self.device == nil { try self.configure() }
        guard self.motion.isDeviceMotionAvailable else {
          throw Issue("Motion sensors unavailable.")
        }
        self.motion.deviceMotionUpdateInterval = 0.05
        self.motion.startDeviceMotionUpdates()
        self.lastPreview = -1
        self.session.startRunning()
        if !self.session.isRunning {
          throw Issue("Camera did not start. Check device availability.")
        }
      } catch { DispatchQueue.main.async { failed(error.localizedDescription) } }
    }
  }
  func stop() {
    queue.async {
      self.watch = nil
      self.finish()
      self.session.stopRunning()
      self.motion.stopDeviceMotionUpdates()
    }
  }

  private func configure() throws {
    guard let d = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back)
    else { throw Issue("Rear wide camera unavailable. Try replay mode.") }
    let input = try AVCaptureDeviceInput(device: d)
    let output = AVCaptureVideoDataOutput()
    output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
    output.alwaysDiscardsLateVideoFrames = true
    output.setSampleBufferDelegate(self, queue: queue)
    let choices = d.formats.compactMap { f -> (AVCaptureDevice.Format, Int, Int32)? in
      let dim = CMVideoFormatDescriptionGetDimensions(f.formatDescription)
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
      let interval = CMTime(value: 1, timescale: CMTimeScale(rate))
      d.activeVideoMinFrameDuration = interval
      d.activeVideoMaxFrameDuration = interval
      d.videoZoomFactor = 1
      if let connection = output.connection(with: .video) {
        if connection.isVideoStabilizationSupported {
          connection.preferredVideoStabilizationMode = .off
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

  func record(to url: URL, done: @escaping (String?) -> Void) {
    queue.async {
      guard let format = self.config, self.session.isRunning, self.recording == nil else {
        DispatchQueue.main.async { done("Camera is not ready.") }
        return
      }
      do { self.recording = try Recording(url: url, format: format, done: done) } catch {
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
      r.writer.cancelWriting()
      DispatchQueue.main.async { r.done(message) }
      return
    }
    r.input.markAsFinished()
    r.writer.finishWriting {
      let error =
        r.writer.status == .completed
        ? nil : r.writer.error?.localizedDescription ?? "Recording interrupted."
      DispatchQueue.main.async { r.done(error) }
    }
  }
  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    let pts = CMSampleBufferGetPresentationTimeStamp(sample)
    if let r = recording {
      if r.first == nil {
        r.first = pts
        r.writer.startSession(atSourceTime: pts)
      }
      if r.input.isReadyForMoreMediaData && !r.input.append(sample) { finish() }
    }
    guard let pixel = CMSampleBufferGetImageBuffer(sample) else { return }
    let g = motion.deviceMotion?.gravity
    let up = g.map { V3($0.y, -$0.x, $0.z) } ?? .zero
    monitorFrame(pixel, pts, up)
    guard !previewing, pts.seconds - lastPreview > (watch == nil ? 0.078 : 0.22),
      let d = device, let info = config
    else { return }
    let activeWatch = watch
    let f = 480 / tan(Double(d.activeFormat.videoFieldOfView) * .pi / 360)
    let scan = recording == nil && (activeWatch != nil || Int(pts.seconds * 10) % 4 == 0)
    previewing = true
    lastPreview = pts.seconds
    previewQueue.async {
      defer { self.queue.async { self.previewing = false } }
      let image = CIImage(cvPixelBuffer: pixel)
      guard let frame = self.context.createCGImage(image, from: image.extent) else { return }
      var suggestion: Pixel?
      if scan {
        do {
          if self.finder == nil { self.finder = try Detector() }
          let candidates = try self.finder?.detections(pixel, at: 0, readout: 0) ?? []
          if let activeWatch,
            candidates.contains(where: { $0.pixel.distance(activeWatch.ball) < 6 })
          {
            self.queue.async {
              if self.watch === activeWatch { activeWatch.verifiedAt = pts.seconds }
            }
          }
          suggestion =
            candidates.filter { $0.pixel.y > 215 }.min {
              $0.pixel.distance(Pixel(480, 390)) < $1.pixel.distance(Pixel(480, 390))
            }?.pixel
        } catch {
          DispatchQueue.main.async { self.failure?(error.localizedDescription) }
        }
      }
      let mark = suggestion
      DispatchQueue.main.async { self.previewCallback?(frame, up, f, mark, info) }
    }
  }
}
