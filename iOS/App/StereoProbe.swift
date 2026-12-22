import AVFoundation
import simd

/// Owned exclusively by Camera's serial queue. Retain only the final image.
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
  }

  let done: (Result<Sample, Error>) -> Void
  private var timing = StereoHandoffTiming()
  private var began: Double?

  init(done: @escaping (Result<Sample, Error>) -> Void) { self.done = done }

  func read(_ sample: CMSampleBuffer, device: AVCaptureDevice, connection: AVCaptureConnection, rate: Int, up: V3)
    -> Result<Sample, Error>?
  {
    let seconds = sample.presentationTimeStamp.seconds
    guard seconds.isFinite else { return .failure(Issue("Missing Main frame times.")) }
    if began == nil { began = seconds }
    guard seconds - (began ?? seconds) >= 0.4 else { return nil }
    guard timing.ready(at: seconds, rate: rate) else { return nil }
    let cadence = timing.cadence
    guard device.deviceType == .builtInWideAngleCamera, device.position == .back,
      abs(device.videoZoomFactor - 1) < 0.001, connection.videoRotationAngle == 0,
      connection.activeVideoStabilizationMode == .off, !connection.isVideoMirrored
    else { return .failure(Issue("Main framing changed during setup. Repeat the check.")) }
    if device.isAdjustingFocus {
      if cadence.duration < 1.5 { return nil }
      return .failure(Issue("Main couldn’t settle focus. Check lighting and retry."))
    }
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
      let stride = CVPixelBufferGetBytesPerRow(buffer)
      for y in 0..<h {
        let line = base.advanced(by: stride * y).assumingMemoryBound(to: UInt8.self)
        for x in 0..<w {
          let i = 4 * x
          let r = Int(line[i + 2]), g = Int(line[i + 1]), b = Int(line[i])
          luma[y * w + x] = UInt8((77 * r + 150 * g + 29 * b) >> 8)
        }
      }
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
    return .success(Sample(frame: frame, measured: measured, cadence: cadence,
      up: V3(up.x, -up.y, up.z), rate: rate, startupCadence: timing.startup,
      exposureSeconds: exposure.isFinite && exposure > 0 ? exposure : nil,
      iso: iso.isFinite && iso > 0 ? iso : nil))
  }
}
