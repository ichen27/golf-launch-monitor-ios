import Foundation
import simd

/// Presentation-time evidence measured on the same output that feeds the writer.
struct StereoCadence: Codable {
  private(set) var first: Double?
  private(set) var last: Double?
  private(set) var frames = 0
  private(set) var largestGap = 0.0
  private(set) var invalid = false

  mutating func append(_ seconds: Double) {
    guard seconds.isFinite, last.map({ seconds > $0 }) ?? true else {
      invalid = true
      return
    }
    if let last { largestGap = max(largestGap, seconds - last) }
    if first == nil { first = seconds }
    last = seconds
    frames += 1
  }

  var duration: Double { (last ?? 0) - (first ?? 0) }
  var fps: Double { duration > 0 ? Double(frames - 1) / duration : 0 }
  var sustained240: Bool {
    !invalid && duration >= 0.5 && (235...245).contains(fps) && largestGap < 0.009
  }
}

/// No camera images in either the clip metadata or the diagnostic report.
struct StereoTrial: Codable {
  struct Lens: Codable {
    let width, height: Int
    let fx, fy, cx, cy, pts: Double
    init(_ frame: StereoFrame) {
      width = frame.width
      height = frame.height
      fx = frame.fx
      fy = frame.fy
      cx = frame.cx
      cy = frame.cy
      pts = frame.pts
    }
  }

  struct Pair: Codable {
    let main, ultra: Lens
    let rotationColumns: [SIMD3<Double>]
    let translationMeters, up: SIMD3<Double>
    init(_ p: StereoPair) {
      main = Lens(p.main)
      ultra = Lens(p.ultra)
      rotationColumns = [p.rotation[0], p.rotation[1], p.rotation[2]]
      translationMeters = p.translation
      up = p.up
    }
  }

  var version = 3
  var id = UUID()
  var date = Date()
  var pairs: [Pair] = []
  var captureFailure: String?
  var floor: StereoFloorResult?
  var sparseFloor: StereoFloorResult?  // Original sampling grid, for comparison only.
  var stillness: StereoHandoffResult?
  var handoff: StereoHandoffResult?
  var nominalHandoff: StereoHandoffResult?
  var highSpeed: Lens?
  var measuredIntrinsics = false
  var configuredFPS: Int?
  var cadence: StereoCadence?
  var deliveredFPS: Double?
  var gravityDriftDegrees: Double?
  var switchSeconds: Double?
  var highSpeedFailure: String?
  var invalidated = false

  var handoffPassed: Bool {
    guard let gravityDriftDegrees, let highSpeed else { return false }
    return !invalidated && captureFailure == nil && highSpeedFailure == nil
      && configuredFPS == 240 && cadence?.sustained240 == true
      && highSpeed.width == 1920 && highSpeed.height == 1080
      && gravityDriftDegrees <= 0.75 && pairs.count >= 3
      && stillness?.accepted == true && handoff?.accepted == true
  }

  var candidateMeters: Double? {
    guard handoffPassed, floor?.accepted == true, let h = floor?.heightMeters,
      (0.30...1.60).contains(h) else { return nil }
    return h
  }

  mutating func checkGravity(_ cameraUp: SIMD3<Double>) {
    guard let reference = pairs.last?.up, simd_length(cameraUp) > 0.95,
      simd_length(reference) > 0.95 else {
      invalidated = true
      return
    }
    let cosine = simd_dot(simd_normalize(reference), simd_normalize(cameraUp))
    let angle = acos(min(1, max(-1, cosine))) * 180 / .pi
    gravityDriftDegrees = max(angle, gravityDriftDegrees ?? 0)
    if angle > 0.75 { invalidated = true }
  }
}
