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
  }

  let done: (Result<Sample, Error>) -> Void
  private var cadence = StereoCadence()
  private var began: Double?

  init(done: @escaping (Result<Sample, Error>) -> Void) { self.done = done }

  func read(_ sample: CMSampleBuffer, device: AVCaptureDevice, rate: Int, up: V3)
    -> Result<Sample, Error>?
  {
    let seconds = sample.presentationTimeStamp.seconds
    guard seconds.isFinite else { return .failure(Issue("Missing Main frame times.")) }
    if began == nil { began = seconds }
    guard seconds - (began ?? seconds) >= 0.4 else { return nil }
    cadence.append(seconds)
    guard cadence.duration >= 0.55 else { return nil }
    guard let buffer = sample.imageBuffer,
      CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess
    else { return .failure(Issue("Couldn’t read the high-speed frame.")) }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(buffer) else {
      return .failure(Issue("Missing high-speed pixels."))
    }
    let w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer)
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    var luma = [UInt8](repeating: 0, count: w * h)
    for y in 0..<h {
      let line = base.advanced(by: stride * y).assumingMemoryBound(to: UInt8.self)
      for x in 0..<w {
        let i = 4 * x
        let r = Int(line[i + 2]), g = Int(line[i + 1]), b = Int(line[i])
        luma[y * w + x] = UInt8((77 * r + 150 * g + 29 * b) >> 8)
      }
    }
    let focal = Double(w) / (2 * tan(Double(device.activeFormat.videoFieldOfView) * .pi / 360))
    guard focal.isFinite, focal > 0 else { return .failure(Issue("Invalid camera angle.")) }
    var fx = focal, fy = focal, cx = Double(w) / 2, cy = Double(h) / 2
    var measured = false
    if let data = CMGetAttachment(sample, key: kCMSampleBufferAttachmentKey_CameraIntrinsicMatrix,
      attachmentModeOut: nil) as? Data, data.count == MemoryLayout<simd_float3x3>.size {
      let m = data.withUnsafeBytes { $0.loadUnaligned(as: simd_float3x3.self) }
      if m[0].x.isFinite && m[1].y.isFinite && m[0].x > 0 && m[1].y > 0
        && m[2].x.isFinite && m[2].y.isFinite {
        fx = Double(m[0].x)
        fy = Double(m[1].y)
        cx = Double(m[2].x)
        cy = Double(m[2].y)
        measured = true
      }
    }
    let frame = StereoFrame(width: w, height: h, luma: luma, fx: fx, fy: fy, cx: cx, cy: cy, pts: seconds)
    return .success(Sample(frame: frame, measured: measured, cadence: cadence,
      up: V3(up.x, -up.y, up.z), rate: rate))
  }
}
