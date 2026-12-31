import AVFoundation
import Accelerate
import simd

/// Owned exclusively by the capture queue. All image buffers are transient.
final class StereoProbe {
  struct Sample {
    let frame: StereoFrame
    let measured: Bool
    let cadence: StereoCadence
    let up: SIMD3<Double>
    let rate: Int
    var startupCadence: StereoCadence?
    var exposureSeconds: Double?
    var iso: Double?
    var motionTime: Double? = nil
    // Only AR keeps prior observations. The last frame, exposure and cadence
    // stay in the original fields for stereo and for timing diagnostics.
    var earlierFrames: [StereoFrame] = []
    var earlierUps: [V3] = []
    var earlierMotionTimes: [Double?] = []
  }

  /// Sample the end of one uninterrupted cadence window. Every callback still
  /// contributes to timing, including the intervals after the first four copies.
  struct ARWindow {
    private var earlier = [Sample]()

    mutating func needsImage(cadence: StereoCadence, ready: Bool, adjustingFocus: Bool) -> Bool {
      guard !adjustingFocus, !cadence.invalid, cadence.duration >= 0.40, let time = cadence.last else {
        earlier.removeAll()
        return false
      }
      if let first = earlier.first,
        first.cadence.first != cadence.first || time - first.frame.pts > 0.20 {
        earlier.removeAll()
      }
      if let last = earlier.last, time - last.frame.pts < 0.032 { return false }
      // Reserve the last image until frame delivery has been measured.
      return earlier.count < 4 || ready
    }

    mutating func add(_ sample: Sample) -> Result<Sample, Error>? {
      guard sample.frame.width == 1920, sample.frame.height == 1080,
        earlier.allSatisfy({ $0.measured == sample.measured })
      else { return .failure(Issue("Main camera format changed. Scan the mat again.")) }
      if earlier.count < 4 {
        earlier.append(sample)
        return nil
      }
      var result = sample
      result.earlierFrames = earlier.map(\.frame)
      result.earlierUps = earlier.map(\.up)
      result.earlierMotionTimes = earlier.map(\.motionTime)
      earlier.removeAll()
      return .success(result)
    }
  }

  let done: (Result<Sample, Error>) -> Void
  private var timing = StereoHandoffTiming()
  private var began: Double?
  let ar: Bool
  private var window = ARWindow()

  init(ar: Bool = false, done: @escaping (Result<Sample, Error>) -> Void) {
    self.ar = ar
    self.done = done
  }

  func read(_ sample: CMSampleBuffer, device: AVCaptureDevice, connection: AVCaptureConnection,
    rate: Int, up: V3, motionTime: Double?) -> Result<Sample, Error>?
  {
    let seconds = sample.presentationTimeStamp.seconds
    guard seconds.isFinite else { return .failure(Issue("Missing Main frame times.")) }
    if began == nil { began = seconds }
    guard seconds - (began ?? seconds) >= 0.4 else { return nil }
    let ready = timing.ready(at: seconds, rate: rate)
    let cadence = timing.cadence
    // Keep the ordinary single-frame diagnostic on a failed timing check.
    let collectingAR = ar && rate == 240 && (!ready || cadence.sustained240)
    guard collectingAR || ready else { return nil }
    let adjusting = device.isAdjustingFocus
    if adjusting && cadence.duration >= 1.5 {
      return .failure(Issue("Main couldn’t settle focus. Check lighting and retry."))
    }
    if collectingAR {
      guard window.needsImage(cadence: cadence, ready: ready, adjustingFocus: adjusting) else { return nil }
    } else if adjusting { return nil }
    guard device.deviceType == .builtInWideAngleCamera, device.position == .back,
      abs(device.videoZoomFactor - 1) < 0.001, connection.videoRotationAngle == 0,
      connection.activeVideoStabilizationMode == .off, !connection.isVideoMirrored
    else { return .failure(Issue("Main framing changed during setup. Repeat the check.")) }
    guard let buffer = sample.imageBuffer,
      CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess
    else { return .failure(Issue("Couldn’t read the high-speed frame.")) }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    let w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer)
    var luma = [UInt8](repeating: 0, count: w * h)
    switch CVPixelBufferGetPixelFormatType(buffer) {
    case kCVPixelFormatType_32BGRA:
      guard let base = CVPixelBufferGetBaseAddress(buffer) else {
        return .failure(Issue("Missing high-speed pixels."))
      }
      // Camera delivers BGRA on the 240 fps callback queue. Use the same
      // integer luma weights as before without a Swift loop over 2M pixels.
      var source = vImage_Buffer(data: base, height: UInt(h), width: UInt(w),
        rowBytes: CVPixelBufferGetBytesPerRow(buffer))
      let status = luma.withUnsafeMutableBytes { bytes in
        var dest = vImage_Buffer(data: bytes.baseAddress, height: UInt(h), width: UInt(w), rowBytes: w)
        return vImageMatrixMultiply_ARGB8888ToPlanar8(&source, &dest, [29, 150, 77, 0],
          256, nil, 0, vImage_Flags(kvImageDoNotTile))
      }
      guard status == kvImageNoError else { return .failure(Issue("Couldn’t read Main luminance.")) }
    case kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange:
      guard CVPixelBufferGetPlaneCount(buffer) == 2,
        CVPixelBufferGetWidthOfPlane(buffer, 0) == w, CVPixelBufferGetHeightOfPlane(buffer, 0) == h,
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, 0) else {
        return .failure(Issue("Missing high-speed luma."))
      }
      let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
      luma.withUnsafeMutableBytes { bytes in
        for y in 0..<h { memcpy(bytes.baseAddress! + y * w, base + y * stride, w) }
      }
    default:
      return .failure(Issue("Unsupported high-speed camera format."))
    }
    let focal = Double(w) / (2 * tan(Double(device.activeFormat.videoFieldOfView) * .pi / 360))
    guard focal.isFinite, focal > 0 else { return .failure(Issue("Invalid camera angle.")) }
    var fx = focal, fy = focal, cx = Double(w) / 2, cy = Double(h) / 2
    var measured = false
    if let attachment = CMGetAttachment(sample, key: kCMSampleBufferAttachmentKey_CameraIntrinsicMatrix,
      attachmentModeOut: nil) {
      guard let data = attachment as? Data, data.count == MemoryLayout<simd_float3x3>.size else {
        return .failure(Issue("Invalid Main camera calibration."))
      }
      let m = data.withUnsafeBytes { $0.loadUnaligned(as: simd_float3x3.self) }
      guard m[0].x.isFinite, m[1].y.isFinite, m[0].x > 0, m[1].y > 0,
        (0..<Float(w)).contains(m[2].x), (0..<Float(h)).contains(m[2].y)
      else { return .failure(Issue("Invalid Main camera calibration.")) }
      fx = Double(m[0].x)
      fy = Double(m[1].y)
      cx = Double(m[2].x)
      cy = Double(m[2].y)
      measured = true
    }
    let frame = StereoFrame(width: w, height: h, luma: luma, fx: fx, fy: fy, cx: cx, cy: cy, pts: seconds)
    let exposure = device.exposureDuration.seconds, iso = Double(device.iso)
    let result = Sample(frame: frame, measured: measured, cadence: cadence,
      up: V3(up.x, -up.y, up.z), rate: rate, startupCadence: timing.startup,
      exposureSeconds: exposure.isFinite && exposure > 0 ? exposure : nil,
      iso: iso.isFinite && iso > 0 ? iso : nil, motionTime: motionTime)
    return collectingAR ? window.add(result) : .success(result)
  }
}
